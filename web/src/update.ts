// MC-508: an open tab learns that a newer web build was deployed. The server names its build in X-Mighty-Build on every answer
// (auth/deploy/vm/nginx-headers.conf); the page asks for `/` headers only, now and then and when the tab comes back, and compares.
// Nothing is stored and nothing is sent but the request itself.

declare const __WEB_RELEASE__: string

const build = /^[a-z0-9][a-z0-9._-]{0,62}$/
const every = 5 * 60_000

export interface Updates {
  /** The deployed build when it is not this page's, else undefined. */
  latest(): string | undefined
  subscribe(change: () => void): () => void
  check(): Promise<void>
  /** Starts the checks; the returned function stops them. */
  watch(): () => void
}

/** `release` is this page's build ID; an empty one (a local build) never checks. `safe` says a reload loses nothing now. */
export function updates(
  release: string,
  ask: () => Promise<Response> = () =>
    fetch('/', { method: 'HEAD', cache: 'no-store', credentials: 'omit', redirect: 'error' }),
  safe: () => boolean = () => false,
  reload: () => void = () => location.reload(),
): Updates {
  let found: string | undefined
  let asking: Promise<void> | undefined
  const watchers = new Set<() => void>()
  const hidden = () => typeof document !== 'undefined' && document.visibilityState === 'hidden'
  // A tab nobody is looking at, with nothing to lose, takes the new build by itself.
  const maybeReload = () => {
    if (found && hidden() && safe()) reload()
  }
  async function check() {
    if (!release) return
    asking ??= (async () => {
      try {
        const answer = await ask()
        const named = answer.ok ? answer.headers.get('x-mighty-build')?.trim() : undefined
        if (named && build.test(named) && named !== release && named !== found) {
          found = named
          for (const watcher of watchers) watcher()
        }
      } catch {
        // Offline or the server is restarting: the next check tries again.
      } finally {
        asking = undefined
      }
      maybeReload()
    })()
    return asking
  }
  return {
    latest: () => found,
    subscribe(change) {
      watchers.add(change)
      return () => {
        watchers.delete(change)
      }
    },
    check,
    watch() {
      if (!release) return () => undefined
      // The window's own timer: it ends with the page (a closed test DOM does not keep Node running).
      const timer = window.setInterval(() => void check(), every)
      const seen = () => (hidden() ? maybeReload() : void check())
      document.addEventListener('visibilitychange', seen)
      window.addEventListener('online', seen)
      void check()
      return () => {
        window.clearInterval(timer)
        document.removeEventListener('visibilitychange', seen)
        window.removeEventListener('online', seen)
      }
    },
  }
}

/** Set by the shell: true while the page shows the start screen, where a reload loses no connection. */
export const startScreen = { shown: false }
/** Text typed into any field (an invitation being pasted) would be lost too. */
function typed() {
  return Array.from(document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input, textarea')).some(
    (field) => field.value !== field.defaultValue,
  )
}
export const pageUpdates = updates(__WEB_RELEASE__, undefined, () => startScreen.shown && !typed())
