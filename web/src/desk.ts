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
import type { Route } from './ui'

const hiddenPage = () => typeof document !== 'undefined' && document.visibilityState === 'hidden'

export type Connected = {
  kind: 'online'
  host: Computer
  info: Info
  data: State
  epoch: number
  refresh: number
  receipts: Result[]
}
// `sending`: a request from this form is on its way, perhaps from a form the user has since left.
export type Draft = { text: string; actionId?: string; sending?: boolean }
export type View =
  | { kind: 'start' }
  | { kind: 'loading'; host: Computer }
  | { kind: 'pending'; host: Computer; phone: boolean }
  | { kind: 'error'; host: Computer; problem: Problem; stage: Stage; unconfirmed: boolean; reconnect: boolean }
  | Connected

// A unique lifetime per selection, including A → B → A. All callbacks carry that lifetime.
export class Desk {
  private view: View = { kind: 'start' }
  private current?: AbortController
  private pipe?: Pipe
  private epoch = 0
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
  constructor(private connect: Connect) {}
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
    this.show({ kind: 'start' })
  }
  private fail(host: Computer, error: unknown, stage: Stage = 'session') {
    const problem = reason(error)
    const connected = this.view.kind === 'online'
    const last = this.view.kind === 'online' ? this.view.host : host
    const reconnect = connected && problem === 'offline'
    const unconfirmed = !!this.pipe && this.receipts.entries(this.receipts.key(host, this.pipe)).length > 0
    this.disconnect()
    this.show({ kind: 'error', host: last, problem, stage, unconfirmed, reconnect })
  }
  select = async (host: Computer) => {
    this.disconnect()
    const epoch = this.epoch
    const controller = (this.current = new AbortController())
    const live = () => !controller.signal.aborted
    let stage: Stage = 'account'
    this.show({ kind: 'loading', host })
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
              this.show({ kind: 'pending', host, phone })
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
      this.show({
        kind: 'online',
        host: { ...host, lastSeen: Date.now() },
        info: header,
        data,
        epoch,
        refresh: 0,
        receipts,
      })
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
  read = async <T>(view: Connected, path: string, schema: z.ZodType<T>) => {
    if (!this.active(view.epoch) || !this.pipe) throw new Failure('gone')
    const result = await this.pipe.request('GET', path)
    if (!this.active(view.epoch)) throw new Failure('gone')
    const parsed = schema.safeParse(result)
    if (!parsed.success) throw new Failure('protocol')
    return parsed.data
  }
  command = async (
    view: Connected,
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
  dismiss = (view: Connected, id: string) => {
    const active = this.active(view.epoch)
    if (!active || !this.pipe) return
    this.receipts.forget(this.receipts.key(view.host, this.pipe), id)
    this.show({ ...active, receipts: active.receipts.filter((old) => old.actionId !== id) })
  }
  // Resume reads for this computer only. A pending or declined pairing is never retried.
  watch = () => {
    const resume = () => {
      this.tell()
      if (hiddenPage()) return this.cancelRetry()
      const view = this.view
      if (view.kind === 'online') void this.refresh()
      if (view.kind === 'error' && view.reconnect && navigator.onLine) void this.select(view.host)
    }
    const offline = () => {
      if (this.view.kind === 'online') this.fail(this.view.host, new Failure('offline'))
    }
    document.addEventListener('visibilitychange', resume)
    window.addEventListener('pageshow', resume)
    window.addEventListener('online', resume)
    window.addEventListener('offline', offline)
    return () => {
      document.removeEventListener('visibilitychange', resume)
      window.removeEventListener('pageshow', resume)
      window.removeEventListener('online', resume)
      window.removeEventListener('offline', offline)
    }
  }
}
