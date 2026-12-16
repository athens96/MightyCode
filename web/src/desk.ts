import { Failure, info, reason, state, type Computer, type Connect, type Info, type Notice, type Pipe, type Problem, type State } from './protocol'

export type Connected = { kind: 'online'; host: Computer; info: Info; data: State; epoch: number; refresh: number }
export type View = { kind: 'start' } | { kind: 'loading' | 'pending'; host: Computer }
  | { kind: 'error'; host: Computer; problem: Problem } | Connected

// A unique lifetime per selection, including A → B → A. All callbacks carry that lifetime.
export class Desk {
  private view: View = { kind: 'start' }
  private current?: AbortController
  private pipe?: Pipe
  private epoch = 0
  private listeners = new Set<() => void>()
  constructor(private connect: Connect) {}

  snapshot = () => this.view
  subscribe = (listener: () => void) => {
    this.listeners.add(listener)
    return () => { this.listeners.delete(listener) }
  }
  private show(view: View) {
    this.view = view
    this.listeners.forEach(listener => listener())
  }
  disconnect = () => {
    ++this.epoch
    this.current?.abort()
    this.pipe?.close()
    this.pipe = undefined
    this.show({ kind: 'start' })
  }
  private fail(host: Computer, error: unknown) {
    this.disconnect()
    this.show({ kind: 'error', host, problem: reason(error) })
  }
  select = async (host: Computer) => {
    this.disconnect()
    const epoch = this.epoch
    const controller = this.current = new AbortController()
    const live = () => !controller.signal.aborted
    this.show({ kind: 'loading', host })
    try {
      const pipe = await this.connect(host, {
        pending: () => { if (live()) this.show({ kind: 'pending', host }) },
        closed: error => { if (live()) this.fail(host, error) },
        notify: notice => { if (live()) this.notify(notice) },
      }, controller.signal)
      if (!live()) return pipe.close()
      this.pipe = pipe
      const header = info.safeParse(await pipe.request('GET', '/m1/info'))
      if (!header.success) throw new Failure('unsupported')
      if (!live()) return
      const data = state.parse(await pipe.request('GET', '/m1/state'))
      if (live()) this.show({ kind: 'online', host: { ...host, lastSeen: Date.now() }, info: header.data, data, epoch, refresh: 0 })
    } catch (error) {
      if (live()) this.fail(host, error)
    }
  }
  private notify({ scope, revision }: Notice) {
    if (this.view.kind !== 'online') return
    if (scope === 'state' && revision !== this.view.data.revision) void this.refresh(revision < this.view.data.revision)
  }
  refresh = async (full = true) => {
    const view = this.view
    if (view.kind !== 'online' || !this.pipe) return
    try {
      const data = state.parse(await this.pipe.request('GET', '/m1/state'))
      if (view === this.view) this.show({ ...view, data, refresh: view.refresh + Number(full || data.revision < view.data.revision) })
    } catch (error) {
      if (view === this.view) this.fail(view.host, error)
    }
  }
}
