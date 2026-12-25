import type { z } from 'zod'
import {
  Failure,
  info,
  reason,
  state,
  type Computer,
  type Connect,
  type Info,
  type Notice,
  type Pipe,
  type Problem,
  type Stage,
  type State,
} from './protocol'
import { receipt, Receipts, type Result } from './receipts'
import type { Shelf } from './shelf'
import type { Route } from './ui'

const hiddenPage = () => typeof document !== 'undefined' && document.visibilityState === 'hidden'

export type Connected = {
  kind: 'online'
  host: Computer
  info: Info
  data: State
  epoch: number
  /** The same while the desk stays with one computer: a lost link and a new one do not change it, so its screens stay in place. */
  visit: number
  refresh: number
  receipts: Result[]
}
/** Where the link of a computer shown without one stands. */
export type Link =
  | { kind: 'loading' }
  | { kind: 'pending'; phone: boolean }
  | { kind: 'error'; problem: Problem; stage: Stage; reconnect: boolean }
/**
 * MC-546: what a computer last sent, shown while there is no link: what this browser stored, or what the tab had when the link
 * dropped. It reads like a connected one, and nothing can be sent: `info.access` allows nothing whatever the computer said.
 */
export type Away = Omit<Connected, 'kind'> & {
  kind: 'stored'
  /** When the computer sent it. */
  at: number
  link: Link
  /** A request of this tab whose answer was lost. */
  unconfirmed: boolean
  /** What the computer allowed then, for what is drawn only; never a right. */
  was: Info['access']
}
/** A computer's screens, with a link or without. */
export type Shown = Connected | Away
// `sending`: a request from this form is on its way, perhaps from a form the user has since left.
export type Draft = { text: string; actionId?: string; sending?: boolean }
export type View =
  | { kind: 'start' }
  | { kind: 'loading'; host: Computer }
  | { kind: 'pending'; host: Computer; phone: boolean }
  | { kind: 'error'; host: Computer; problem: Problem; stage: Stage; unconfirmed: boolean; reconnect: boolean }
  | Shown

// What is shown stays when the link fails in one of these ways. Any other takes it off the screen.
const passing: ReadonlySet<Problem> = new Set<Problem>(['offline', 'timeout', 'slow', 'busy', 'authOffline'])
// The computer no longer lets this browser in, or is another one: what is stored of it goes too.
const refusals: ReadonlySet<Problem> = new Set<Problem>(['revoked', 'denied', 'keyChanged'])
const nothing: Info['access'] = { read: true, execute: false, respond: false, settings: false }

// A unique lifetime per selection, including A → B → A. All callbacks carry that lifetime.
export class Desk {
  private view: View = { kind: 'start' }
  private current?: AbortController
  private pipe?: Pipe
  private epoch = 0
  private visit = 0
  private shelf?: Shelf
  // The panes of the last state of this link, so what is stored of one that went is deleted.
  private panes?: ReadonlySet<string>
  private listeners = new Set<() => void>()
  private receipts = new Receipts()
  private updating?: Promise<void>
  private queued: 'full' | 'changes' | undefined
  private checking?: Promise<void>
  private early?: Notice
  // A state read the computer refused as busy is tried again after a pause, never ends the link (MC-514).
  private later?: ReturnType<typeof setTimeout>
  // What this link last told the computer about the tab, so it is told only of a change.
  private told?: boolean
  // Unsent text, the request a form waits for and the open screen outlive a disconnect, per computer.
  // Memory only: they end with the tab or the account.
  readonly drafts = new Map<string, Draft>()
  // Every form on screen for a draft redraws when it changes, even when a form the user left changed it.
  readonly draftWatchers = new Set<() => void>()
  readonly routes = new Map<string, Route>()
  // Whether the sidebar is folded, for every computer in this tab (MC-504), and the workspaces closed in it. Not in web storage.
  readonly folded = { sidebar: false }
  readonly closed = new Map<string, ReadonlySet<string>>()
  /** `shelves`: the stored data of a computer, only for one linked to the signed-in account (App.tsx). */
  constructor(
    private connect: Connect,
    private shelves: (host: Computer) => Shelf | undefined = () => undefined,
  ) {}
  forget = () => {
    this.receipts.clear()
    this.drafts.clear()
    for (const notify of this.draftWatchers) notify()
    this.routes.clear()
    this.closed.clear()
  }

  snapshot = () => this.view
  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => {
      this.listeners.delete(listener)
    }
  }
  private show(view: View) {
    this.view = view
    this.listeners.forEach((listener) => listener())
  }
  private cancelRetry() {
    clearTimeout(this.later)
    this.later = undefined
  }
  disconnect = () => {
    this.end()
    this.leave()
    this.show({ kind: 'start' })
  }
  /** Ends the link. What is shown next is the caller's. */
  private end() {
    ++this.epoch
    this.current?.abort()
    this.pipe?.close()
    this.pipe = undefined
    this.updating = undefined
    this.checking = undefined
    this.queued = undefined
    this.early = undefined
    this.cancelRetry()
    this.told = undefined
    this.panes = undefined
  }
  /** Ends the visit: nothing read for it is shown any more. */
  private leave() {
    ++this.visit
    this.shelf?.close()
    this.shelf = undefined
  }
  private away(view: Shown, link: Link, unconfirmed = false): Away {
    const stored = view.kind === 'stored' ? view : undefined
    return {
      ...view,
      kind: 'stored',
      epoch: this.epoch,
      info: { ...view.info, access: nothing },
      was: stored?.was ?? view.info.access,
      at: stored?.at ?? view.host.lastSeen,
      unconfirmed: unconfirmed || !!stored?.unconfirmed,
      link,
    }
  }
  private fail(host: Computer, error: unknown, stage: Stage = 'session') {
    const problem = reason(error)
    const view = this.view
    const shown = view.kind === 'online' || view.kind === 'stored' ? view : undefined
    const reconnect = view.kind === 'online' && problem === 'offline'
    const lost = !!this.pipe && this.receipts.entries(this.receipts.key(host, this.pipe)).length > 0
    const unconfirmed = lost || (view.kind === 'stored' && view.unconfirmed)
    if (refusals.has(problem)) this.shelf?.drop()
    this.end()
    if (passing.has(problem)) {
      this.shelf?.flush()
      if (shown) return this.show(this.away(shown, { kind: 'error', problem, stage, reconnect }, unconfirmed))
    } else this.leave()
    this.show({ kind: 'error', host: shown?.host ?? host, problem, stage, unconfirmed, reconnect })
  }
  /** What this browser stored of the computer, shown until the computer answers. It never takes the place of anything newer. */
  private async restore(host: Computer) {
    const { visit, shelf } = this
    if (!shelf) return
    const [header, data] = await Promise.all([shelf.get('/m1/info', info), shelf.get('/m1/state', state)])
    const view = this.view
    if (!header || !data || visit !== this.visit) return
    if (view.kind !== 'loading' && view.kind !== 'pending' && view.kind !== 'error') return
    const { epoch } = this
    const base: Connected = { kind: 'online', host, info: header.data, data: data.data, epoch, visit, refresh: 0, receipts: [] }
    const link: Link = view.kind === 'loading' ? { kind: 'loading' } : view
    this.show({ ...this.away(base, link, view.kind === 'error' && view.unconfirmed), at: data.at })
  }
  /** Keeps what the computer just sent, and drops what is stored of panes it no longer shows this browser. */
  private keep(data: State, capabilities: readonly string[], header?: Info) {
    const before = this.panes
    this.panes = new Set(data.sessions.map((pane) => pane.id))
    if (!this.shelf) return
    if (header) this.shelf.put('/m1/info', header)
    this.shelf.put('/m1/state', data)
    if (!before || header || [...before].some((pane) => !this.panes?.has(pane))) this.shelf.prune(this.panes, capabilities)
  }
  select = async (host: Computer) => {
    // The same computer again: its screens stay as they are until it answers.
    const { view } = this
    const same = (view.kind === 'online' || view.kind === 'stored') && view.host.serverId === host.serverId && view.host.publicKey === host.publicKey
    this.end()
    if (same) this.shelf?.close()
    else this.leave()
    this.shelf = this.shelves(host)
    const epoch = this.epoch
    const controller = (this.current = new AbortController())
    const live = () => !controller.signal.aborted
    let stage: Stage = 'account'
    if (same) this.show(this.away(view, { kind: 'loading' }))
    else {
      this.show({ kind: 'loading', host })
      void this.restore(host)
    }
    try {
      const pipe = await this.connect(
        host,
        {
          stage: (step) => {
            stage = step
          },
          pending: (phone = false) => {
            if (live()) {
              stage = 'approval'
              const { view } = this
              this.show(view.kind === 'stored' ? { ...view, link: { kind: 'pending', phone } } : { kind: 'pending', host, phone })
            }
          },
          closed: (error) => {
            if (live()) this.fail(host, error, stage)
          },
          notify: (notice) => {
            if (live()) this.notify(notice)
          },
        },
        controller.signal,
      )
      if (!live()) return pipe.close()
      this.pipe = pipe
      this.tell()
      stage = 'capabilities'
      const header = await this.header(pipe)
      if (!live()) return
      stage = 'state'
      const data = await this.baseline(pipe)
      stage = 'session'
      if (!live()) return
      const receipts = this.receipts
        .entries(this.receipts.key(host, pipe))
        .map(({ actionId }): Result => ({ actionId, state: 'pending' }))
      // Whatever its revision, the computer's answer takes the place of what was stored.
      const before = this.view
      this.show({
        kind: 'online',
        host: { ...host, lastSeen: Date.now() },
        info: header,
        data,
        epoch,
        visit: this.visit,
        refresh: before.kind === 'stored' ? before.refresh : 0,
        receipts,
      })
      this.keep(data, header.capabilities, header)
      if (this.early) this.notify(this.early)
      await this.reconcile()
    } catch (error) {
      if (live()) this.fail(host, error, stage)
    }
  }
  private async baseline(pipe: Pipe) {
    const result = state.safeParse(await pipe.request('GET', '/m1/state'))
    if (!result.success) throw new Failure('protocol')
    return result.data
  }
  private async header(pipe: Pipe) {
    const header = info.safeParse(await pipe.request('GET', '/m1/info'))
    if (!header.success) throw new Failure('unsupported')
    return header.data
  }
  private active(epoch: number) {
    return this.view.kind === 'online' && epoch === this.epoch ? this.view : undefined
  }
  private notify(notice: Notice) {
    if (notice.scope !== 'state') return
    if (this.view.kind !== 'online') {
      this.early = notice
      return
    }
    if (notice.revision === this.view.data.revision) return
    // A hidden tab reads nothing; showing it reads the state again (watch).
    if (hiddenPage()) return
    void this.refresh(notice.revision < this.view.data.revision)
  }
  // MC-514: a computer that knows the frame looks for changes less often while the tab is hidden. An older one ignores it.
  private tell() {
    const hidden = hiddenPage()
    if (!this.pipe || this.told === hidden) return
    this.told = hidden
    this.pipe.hidden?.(hidden)
  }
  refresh = (full = true): Promise<void> => {
    if (this.view.kind !== 'online' || !this.pipe) return Promise.resolve()
    if (full) this.cancelRetry()
    this.queued = full || this.queued === 'full' ? 'full' : 'changes'
    if (!this.updating) {
      const epoch = this.epoch
      this.updating = this.update(epoch, this.pipe).finally(() => {
        if (this.active(epoch)) {
          this.updating = undefined
          if (this.queued) void this.refresh(this.queued === 'full')
        }
      })
    }
    return this.updating
  }
  private async update(epoch: number, pipe: Pipe) {
    let full = false
    try {
      while (this.queued && this.active(epoch)) {
        full = this.queued === 'full'
        this.queued = undefined
        let header = full ? await this.header(pipe) : undefined
        if (!this.active(epoch)) return
        const data = await this.baseline(pipe)
        const old = this.active(epoch)
        if (!old) return
        const backwards = data.revision < old.data.revision
        if (backwards && !header) header = await this.header(pipe)
        const view = this.active(epoch)
        if (!view) return
        this.show({
          ...view,
          host: { ...view.host, lastSeen: Date.now() },
          info: header ?? view.info,
          data,
          refresh: view.refresh + Number(full || backwards),
        })
        this.keep(data, (header ?? view.info).capabilities, header)
        if (full) await this.reconcile()
      }
    } catch (error) {
      const view = this.active(epoch)
      if (!view) return
      if (error instanceof Failure && error.reason === 'busy') {
        // The computer has too much to answer just now. The link stays; the state is read again in a moment.
        const again = full || this.queued === 'full'
        this.queued = undefined
        this.cancelRetry()
        // A refusal can arrive after the tab was hidden. Showing it already requests a full refresh.
        if (hiddenPage()) return
        this.later = setTimeout(() => {
          this.later = undefined
          if (this.active(epoch) && !hiddenPage()) void this.refresh(again)
        }, 2000)
        return
      }
      this.fail(view.host, error, 'state')
    }
  }
  /** Whether this link is still the one open. */
  linked = (epoch: number) => !!this.active(epoch)
  read = async <T>(view: Shown, path: string, schema: z.ZodType<T>) => {
    if (this.view.kind === 'stored' && this.epoch === view.epoch) throw new Failure('offline')
    if (!this.active(view.epoch) || !this.pipe) throw new Failure('gone')
    const result = await this.pipe.request('GET', path)
    if (!this.active(view.epoch)) throw new Failure('gone')
    const parsed = schema.safeParse(result)
    if (!parsed.success) throw new Failure('protocol')
    this.shelf?.put(path, parsed.data)
    return parsed.data
  }
  /** The stored reply of `path`, while the computer it was asked for is still the one shown. */
  stored = async <T>(view: Shown, path: string, schema: z.ZodType<T>) => {
    if (view.visit !== this.visit) return undefined
    const found = await this.shelf?.get(path, schema)
    return view.visit === this.visit ? found : undefined
  }
  command = async (
    view: Shown,
    path: string,
    input: unknown,
    permission: 'execute' | 'respond' = 'execute',
    bot?: { paneId: string; jobKey?: string },
  ) => {
    const latest = this.active(view.epoch)
    if (!latest || !this.pipe) throw new Failure('offline')
    if (!latest.info.access[permission]) throw new Failure('denied')
    const key = this.receipts.key(view.host, this.pipe)
    const actionId = this.receipts.start(key)
    let value: unknown
    try {
      value = await this.pipe.request('POST', path, { actionId, input, ...(bot ? { bot } : {}) })
    } catch (error) {
      if (error instanceof Failure && error.status && error.status < 500) {
        this.receipts.forget(key, actionId)
        if (this.active(view.epoch)) void this.refresh(true)
        throw error
      }
      const active = this.active(view.epoch)
      if (active) {
        this.show({ ...active, receipts: [...active.receipts, { actionId, state: 'unknown' }] })
        void this.reconcile()
      }
      throw new Failure('unknown', undefined, actionId)
    }
    if (!this.active(view.epoch)) throw new Failure('unknown', undefined, actionId)
    this.receipts.forget(key, actionId)
    void this.refresh(false)
    return value
  }
  reconcile = (): Promise<void> => {
    if (this.checking) return this.checking
    const view = this.view
    if (view.kind !== 'online' || !this.pipe) return Promise.resolve()
    const key = this.receipts.key(view.host, this.pipe)
    this.checking = Promise.resolve().then(async () => {
      // Another command can lose its reply during a lookup. Check each ID once per pass.
      const seen = new Set<string>()
      try {
        for (;;) {
          const next = this.active(view.epoch)?.receipts.find(
            (item) => (item.state === 'unknown' || item.state === 'pending') && !seen.has(item.actionId),
          )
          if (!next) return
          seen.add(next.actionId)
          await this.checkReceipt(view, key, next.actionId)
        }
      } finally {
        if (this.active(view.epoch)) this.checking = undefined
      }
    })
    return this.checking
  }
  private async checkReceipt(view: Connected, key: string, actionId: string) {
    let result: Result
    try {
      const checked = await this.read(view, '/m1/requests/' + actionId, receipt)
      result = { actionId, ...checked }
    } catch {
      result = { actionId, state: 'unknown' }
    }
    const active = this.active(view.epoch)
    if (!active) return
    if (result.state === 'accepted' || result.state === 'rejected') {
      this.receipts.forget(key, actionId)
      void this.refresh(false)
    }
    this.show({ ...active, receipts: active.receipts.map((old) => (old.actionId === actionId ? result : old)) })
  }
  dismiss = (view: Shown, id: string) => {
    const active = this.active(view.epoch)
    if (!active || !this.pipe) return
    this.receipts.forget(this.receipts.key(view.host, this.pipe), id)
    this.show({ ...active, receipts: active.receipts.filter((old) => old.actionId !== id) })
  }
  // Resume reads for this computer only. A pending or declined pairing is never retried.
  watch = () => {
    const resume = () => {
      this.tell()
      if (hiddenPage()) {
        this.shelf?.flush()
        return this.cancelRetry()
      }
      this.shelf?.wake()
      const view = this.view
      if (view.kind === 'online') void this.refresh()
      const lost = view.kind === 'stored' ? view.link : view
      if (view.kind !== 'start' && lost.kind === 'error' && lost.reconnect && navigator.onLine) void this.select(view.host)
    }
    const leaving = () => this.shelf?.flush()
    const offline = () => {
      if (this.view.kind === 'online') this.fail(this.view.host, new Failure('offline'))
    }
    document.addEventListener('visibilitychange', resume)
    window.addEventListener('pageshow', resume)
    window.addEventListener('pagehide', leaving)
    window.addEventListener('online', resume)
    window.addEventListener('offline', offline)
    return () => {
      document.removeEventListener('visibilitychange', resume)
      window.removeEventListener('pageshow', resume)
      window.removeEventListener('pagehide', leaving)
      window.removeEventListener('online', resume)
      window.removeEventListener('offline', offline)
    }
  }
}
