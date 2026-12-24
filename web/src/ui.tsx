import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent,
  type ReactNode,
} from 'react'
import type { z } from 'zod'
import { Icon, type IconName } from '../../native/windows/web/src/icons/Icon'
import { t, w, type Word } from './i18n'
import type { BotRead } from './botData'
import type { Desk, Connected, Draft } from './desk'
import type { LoopRead } from './loopData'
import { Failure, reason, type Problem, type Session } from './protocol'

export type Route =
  | { section: 'workspaces'; sessionId?: string; createIn?: string }
  | { section: 'bots'; id?: string; chat?: boolean }
  | { section: 'loops'; id?: string; create?: boolean; seed?: Seed }
  | { section: 'inbox'; sessionId?: string; requestId?: string; approvalId?: string; reportId?: string }
export type Seed = { workspaceId?: string; goal?: string }
export type Read<T> = { data?: T; error?: Problem; updating: boolean; retry: () => void }
export type Screen = {
  view: Connected
  desk: Desk
  route: Route
  go: (route: Route) => void
  /** What the frame read for its sidebar, so no screen reads it again. */
  bots?: BotRead
  loops?: LoopRead
}
/** What the main area shows, or nothing chosen: on a phone it covers the sidebar then. The inbox is a list of its own. */
export function chosen(route: Route): string | undefined {
  if (route.section === 'inbox') return 'inbox'
  if (route.section === 'workspaces') return route.sessionId ?? (route.createIn && 'new/' + route.createIn)
  return route.id
}

const pageHidden = () => typeof document !== 'undefined' && document.visibilityState === 'hidden'
function onVisibility(listener: () => void) {
  document.addEventListener('visibilitychange', listener)
  return () => document.removeEventListener('visibilitychange', listener)
}
/** Whether this tab is hidden (another tab, a minimised window, a locked phone). */
export const useHidden = () => useSyncExternalStore(onVisibility, pageHidden, () => false)

type Loaded<T> = { key: string; version: string; forced: string; data?: T; error?: Problem }
type Reading = { key: string; busy: boolean; started: number }
/**
 * Reads are scoped to the selected computer, the requested resource, and its revision.
 * A different path loses the old data synchronously, before React runs the next effect.
 *
 * MC-514: one read of a resource at a time. A revision that moves meanwhile is read when that read returns, and the revisions
 * between are skipped. With `every`, a resource whose revision alone moved is read at most once in that many milliseconds, the
 * last revision always read at the end. Nothing is read while the tab is hidden; showing it reads what moved.
 */
export function useRead<T>(
  { desk, view }: Pick<Screen, 'desk' | 'view'>,
  path: string | undefined,
  rev: number | undefined,
  schema: z.ZodType<T>,
  every = 0,
) {
  const [loaded, setLoaded] = useState<Loaded<T>>()
  const [attempt, retry] = useState(0)
  const [wake, setWake] = useState(0)
  const hidden = useHidden()
  const key = [view.epoch, path].join('/')
  // A reconnect, a full refresh or Retry is read at once; a revision that moved waits for `every`.
  const forced = [view.refresh, attempt].join('/')
  const version = [rev, forced].join('/')
  const reading = useRef<Reading>(undefined)
  const latest = useRef({ view, schema })
  latest.current = { view, schema }
  useEffect(
    () => () => {
      reading.current = undefined
    },
    [],
  )
  const match = path && loaded?.key === key ? loaded : undefined
  useEffect(() => {
    if (!path || hidden || match?.version === version) return
    let run = reading.current
    if (run?.key !== key) run = reading.current = { key, busy: false, started: -Infinity }
    if (run.busy) return
    const wait = match?.forced === forced ? run.started + every - Date.now() : 0
    if (wait > 0) {
      const timer = setTimeout(() => setWake((n) => n + 1), wait)
      return () => clearTimeout(timer)
    }
    run.busy = true
    run.started = Date.now()
    const done = (next: Loaded<T>) => {
      run.busy = false
      if (reading.current === run) setLoaded(next)
    }
    void desk.read(latest.current.view, path, latest.current.schema).then(
      (data) => done({ data, key, version, forced }),
      (error) => done({ error: reason(error), key, version, forced }),
    )
  }, [desk, path, key, version, forced, hidden, match, wake, every])
  return {
    data: match?.data,
    error: match?.error,
    updating: match?.version !== version,
    retry: () => retry((v) => v + 1),
  }
}

export function useTask() {
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState<{ error: boolean; key: Word }>()
  const lock = useRef(false)
  const mounted = useRef(true)
  useEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])
  const run = async (work: () => Promise<Word | void>) => {
    if (lock.current || !mounted.current) return
    lock.current = true
    setBusy(true)
    setMessage(undefined)
    try {
      const success = await work()
      if (success && mounted.current) setMessage({ error: false, key: success })
    } catch (error) {
      if (mounted.current) setMessage({ error: true, key: reason(error) })
    } finally {
      lock.current = false
      if (mounted.current) setBusy(false)
    }
  }
  const notice = message && <small role={message.error ? 'alert' : 'status'}>{w(message.key)}</small>
  return { busy, run, notice, live: () => mounted.current, clear: () => setMessage(undefined) }
}

// A form's text and its unconfirmed request, kept on the desk for this computer and command path.
// After a lost reply the form stays locked until the receipt is accepted (the text is cleared),
// rejected or dismissed (the text stays). Resending would get a new action ID that no lookup can match.
export function useDraft({ desk, view }: Pick<Screen, 'desk' | 'view'>, path: string) {
  const key = view.host.serverId + ' ' + path
  // The desk holds the draft, so a form opened again sees what the form it replaced did after it closed.
  const subscribe = useCallback(
    (notify: () => void) => {
      desk.draftWatchers.add(notify)
      return () => {
        desk.draftWatchers.delete(notify)
      }
    },
    [desk],
  )
  const current = () => desk.drafts.get(key) ?? noDraft
  const draft = useSyncExternalStore(subscribe, current)
  function save(next: Draft) {
    if (next.text || next.actionId || next.sending) desk.drafts.set(key, next)
    else desk.drafts.delete(key)
    for (const notify of desk.draftWatchers) notify()
  }
  const result = draft.actionId ? view.receipts.find((item) => item.actionId === draft.actionId) : undefined
  const checking = result?.state === 'unknown' || result?.state === 'pending'
  const settled = draft.actionId && !checking ? (result?.state ?? 'dismissed') : undefined
  useEffect(() => {
    if (settled) save({ text: settled === 'accepted' ? '' : current().text, ...(current().sending ? { sending: true } : {}) })
  }, [settled])
  return {
    text: draft.text,
    // A request still on its way or a lost reply being checked: the form sends nothing.
    waiting: checking || draft.sending === true,
    edit: (text: string) => save({ ...current(), text }),
    // Sends once: false when this form, or the one it replaced, has a request on its way or a reply being checked.
    async send<T>(work: () => Promise<T>): Promise<T | undefined> {
      const now = current()
      if (now.sending || now.actionId) return undefined
      save({ ...now, sending: true })
      try {
        return await work()
      } catch (error) {
        // A lost reply holds the form even if it closed in the meantime.
        if (error instanceof Failure && error.reason === 'unknown' && error.actionId) save({ ...current(), actionId: error.actionId })
        throw error
      } finally {
        const { sending: _, ...rest } = current()
        save(rest)
      }
    },
    // How to get out: the receipt bar's check or, once the person knows it did not run, its dismiss (MC-515).
    notice: checking && <small role="status">{w('sendLocked', { check: w('checkAgain'), dismiss: w('dismiss') })}</small>,
  }
}

const noDraft: Draft = { text: '' }

export function Loading({ error, retry }: { error?: Problem; retry?: () => void }) {
  return (
    <div className="empty">
      <Icon name={error ? 'triangle-alert' : 'loader-circle'} size={24} />
      <p role={error ? 'alert' : 'status'}>{w(error ?? 'loading')}</p>
      {error && retry && <button onClick={retry}>{w('tryAgain')}</button>}
    </div>
  )
}
export function Empty({ icon, title, children }: { icon: IconName; title: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <Icon name={icon} size={28} />
      <h2>{title}</h2>
      {children}
    </div>
  )
}
const lost = () => !document.activeElement || document.activeElement === document.body
const usable = (element: HTMLElement) =>
  element.isConnected && !(element as HTMLButtonElement).disabled && !element.closest('fieldset:disabled')

/**
 * MC-536: Safari does not focus a button that is clicked; the focus falls to the page or a region around it, and whatever returns
 * the focus later returns it there. So the button gets it, as in the other browsers, before its own click handler runs. A field
 * that keeps its focus (a tap on a phone) is left alone.
 */
if (typeof document !== 'undefined')
  document.addEventListener(
    'click',
    (event) => {
      const control = event.target instanceof Element ? event.target.closest<HTMLElement>('button, a[href], summary') : null
      const focused = document.activeElement
      if (control && control !== focused && (!focused || focused.contains(control))) control.focus({ preventScroll: true })
    },
    true,
  )

/**
 * MC-515: puts focus back where it was once `ready`, when it fell to the page meanwhile because the control it was on went
 * away or was disabled. `remember` takes the element to return to (by default the focused one); `fallback` is asked when that
 * element is gone.
 */
export function useFocusReturn(ready: boolean, fallback?: () => HTMLElement | null | undefined) {
  const target = useRef<HTMLElement | null>(null)
  useEffect(() => {
    if (!ready || !target.current) return
    const element = target.current
    target.current = null
    if (!lost()) return
    const next = usable(element) ? element : fallback?.()
    if (next && usable(next)) next.focus()
  })
  return useCallback((element: Element | null = document.activeElement) => {
    target.current = element instanceof HTMLElement && element !== document.body ? element : null
  }, [])
}

/**
 * MC-515: a confirmation the way the composer's stop works. Its Cancel takes focus (`autoFocus`), Escape closes it, and focus
 * returns to the button that opened it once `ready` (not busy).
 */
export function useConfirm<T>(ready = true, fallback?: () => HTMLElement | null | undefined) {
  const [pending, set] = useState<T>()
  const back = useFocusReturn(ready && pending === undefined, fallback)
  return {
    pending,
    open(value: T, opener?: Element | null) {
      back(opener ?? document.activeElement)
      set(() => value)
    },
    close: () => set(undefined),
    onKeyDown(event: KeyboardEvent) {
      if (event.key !== 'Escape' || event.nativeEvent.isComposing) return
      event.preventDefault()
      event.stopPropagation()
      set(undefined)
    },
  }
}

/**
 * MC-515: the detail beside a list. On a narrow screen the list hides while a detail is open, so opening one moves focus into
 * it and closing it returns focus to the row it came from. `key` names what the detail shows.
 */
export function useDetailFocus(key: string | undefined) {
  const split = useRef<HTMLDivElement>(null)
  const detail = useRef<HTMLDivElement>(null)
  const returnTo = useRef<HTMLElement | null>(null)
  useLayoutEffect(() => {
    if (key) {
      returnTo.current = split.current?.querySelector<HTMLElement>('.listing [aria-current="true"]') ?? returnTo.current
      detail.current?.focus()
    } else if (returnTo.current) {
      const target = returnTo.current
      returnTo.current = null
      if (usable(target)) target.focus()
    }
  }, [key])
  return { split, detail: { ref: detail, tabIndex: key ? -1 : undefined, role: key ? 'region' : undefined } }
}

/** What the sidebar's choice shows (`of`), which takes focus as it opens; the frame returns focus to the row (Shell.tsx). */
export function Detail({ of, label, children }: { of: string | undefined; label?: string; children: ReactNode }) {
  const { detail } = useDetailFocus(of)
  return (
    <div className="detail" {...detail} aria-label={of ? label : undefined}>
      {children}
    </div>
  )
}

export function Back({ onClick, className }: { onClick: () => void; className?: string }) {
  return (
    <button className={'plain iconBtn' + (className ? ' ' + className : '')} aria-label={w('goBack')} onClick={onClick}>
      <Icon name="chevron-left" size={20} />
    </button>
  )
}
/** What waits on a person in a window: its questions and permissions, and a step only the computer can show. */
export const needsYou = (s: Session) => s.pendingPermissions + s.pendingQuestions + Number(s.hostOnly ?? false)
export function Status({ session }: { session: Session }) {
  const pending = session.pendingPermissions + session.pendingQuestions
  const name = pending ? 'waiting' : session.status
  return (
    <span className={'badge ' + name}>
      {w(name)}
      {pending > 0 ? ' · ' + pending : ''}
    </span>
  )
}
// Preserve line breaks in messages, but make control codes that could disguise a file or approval visible.
export function literal(value: string) {
  return value.replace(/[\u202a-\u202e\u2066-\u2069]/giu, (c) => '\\u' + c.charCodeAt(0).toString(16).toUpperCase())
}
export function Text({ children }: { children: string }) {
  return (
    <div className="prose" dir="auto">
      {literal(children)}
    </div>
  )
}
/** Characters as people count them, for a counter beside a field (the limit itself stays in bytes). */
export function characters(text: string) {
  return [...text].length
}
export function bytes(text: string) {
  return new TextEncoder().encode(text).length
}
