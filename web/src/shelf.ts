// MC-546: what the page keeps of a computer between visits, as the desk uses it. This file is part of the first page: it only
// gathers what was read and says when to write. The database and its encryption (stored.ts) load once an account is signed in.
import type { z } from 'zod'
import type { Account } from './account'
import type { Computer } from './protocol'
import type { Records } from './stored'

/** At most one write of what changed in this many milliseconds; the first one waits only for the reads that come together. */
export const SAVE_EVERY = 5000
export const SAVE_FIRST = 300

/** What is kept, by the exact path it was read from. Older pages, receipts, a run's original and a loop's rounds are not. */
export type Kind = 'base' | 'pane' | 'flow'
export function kindOf(path: string): { kind: Kind; pane?: string } | undefined {
  if (['/m1/info', '/m1/state', '/m1/bots', '/m1/loops'].includes(path)) return { kind: 'base' }
  const [, pane, flow] = /^\/m1\/sessions\/([^/?]+)(\/mighty(?:\?view=\w+)?)?$/.exec(path) ?? []
  if (!pane) return undefined
  return { kind: flow ? 'flow' : 'pane', pane: decodeURIComponent(pane) }
}

export type Kept<T> = { at: number; data: T }
const hidden = () => typeof document !== 'undefined' && document.visibilityState === 'hidden'

/** The stored data of one computer while the desk shows it. Every failure is "nothing stored"; none reaches the page. */
export class Shelf {
  private waiting = new Map<string, Kept<unknown>>()
  private timer?: ReturnType<typeof setTimeout>
  private last = -Infinity
  private closed = false
  private dropped = false
  private tail: Promise<unknown> = Promise.resolve()
  constructor(
    private records: Promise<Records | undefined>,
    private host: Computer,
  ) {}

  /** The stored reply of `path`, checked like a live one. One that no longer fits is deleted. */
  async get<T>(path: string, schema: z.ZodType<T>): Promise<Kept<T> | undefined> {
    try {
      await this.tail
      const records = await this.records
      const found = this.dropped ? undefined : await records?.get(this.host, path)
      if (!found || this.dropped) return undefined
      const parsed = schema.safeParse(found.data)
      if (parsed.success) return { at: found.at, data: parsed.data }
      await records?.remove(this.host, path, found.at)
    } catch {
      /* As if nothing was stored. */
    }
    return undefined
  }
  put(path: string, data: unknown) {
    if (this.closed || !kindOf(path)) return
    this.waiting.set(path, { at: Date.now(), data })
    this.wake()
  }
  /** Plans the next write. A hidden tab writes nothing but what `flush` takes as it hides. */
  wake() {
    if (this.timer !== undefined || !this.waiting.size || hidden()) return
    this.timer = setTimeout(() => {
      this.timer = undefined
      if (!hidden()) this.flush()
    }, Math.max(SAVE_FIRST, this.last + SAVE_EVERY - Date.now()))
  }
  flush() {
    clearTimeout(this.timer)
    this.timer = undefined
    if (!this.waiting.size) return
    this.last = Date.now()
    const batch = [...this.waiting]
    this.waiting.clear()
    this.next(async (records) => {
      for (const [path, { at, data }] of batch) await records.put(this.host, path, data, at, () => !this.dropped)
    })
  }
  /** After a fresh state: what is stored of panes and features this browser no longer sees goes. */
  prune(panes: ReadonlySet<string>, capabilities: readonly string[]) {
    for (const path of this.waiting.keys()) {
      const pane = kindOf(path)?.pane
      if (pane !== undefined && !panes.has(pane)) this.waiting.delete(path)
    }
    this.next((records) => records.prune(this.host, panes, capabilities))
  }
  private next(work: (records: Records) => Promise<void>) {
    this.tail = this.tail.then(async () => {
      const records = await this.records
      if (records && !this.dropped) await work(records)
    }).catch(() => {})
  }
  /** The desk leaves the computer: what waits is written, nothing after it. */
  close() {
    this.flush()
    this.closed = true
  }
  /** The computer refused this browser: nothing of it stays, and what was on its way to the database does not arrive. */
  drop() {
    this.closed = this.dropped = true
    clearTimeout(this.timer)
    this.waiting.clear()
    void this.records.then((records) => records?.drop(this.host)).catch(() => {})
  }
}

type Module = typeof import('./stored')
/** The signed-in account's store: opened once the account server confirmed the sign-in, deleted with the sign-out. */
export class Stock {
  private open?: { account: string; records: Promise<Records | undefined> }
  private clearing: Promise<unknown> = Promise.resolve()
  constructor(private load: () => Promise<Module> = () => import('./stored')) {}

  /** The account and the computers it has now. A computer that left the list, or has another key, loses its stored data. */
  use({ account, computers }: Pick<Account, 'account' | 'computers'>) {
    if (this.open && this.open.account !== account) this.forget()
    if (!this.open) {
      const records = this.clearing.then(this.load).then((module) => module.openRecords(account))
      this.open = { account, records: records.catch(() => undefined) }
    }
    const { records } = this.open
    void records.then((opened) => opened?.known(computers)).catch(() => {})
    return records
  }
  shelf(account: Pick<Account, 'account' | 'computers'>, host: Computer): Shelf | undefined {
    if (!account.computers.some((c) => c.serverId === host.serverId && c.publicKey === host.publicKey)) return undefined
    return new Shelf(this.use(account), host)
  }
  /** Signed out, here or in another tab. A write under way finds its key gone. */
  forget() {
    const open = this.open
    this.open = undefined
    if (!open) return
    this.clear(async () => {
      const records = await open.records
      // Records that did not open here may still hold what an earlier visit left.
      await (records ? records.forget() : (await this.load()).forgetAccount(open.account))
    })
  }
  /** The account server says nobody is signed in: whoever was here before left nothing. */
  nobody() {
    this.open = undefined
    this.clear(async () => (await this.load()).forgetAll())
  }
  private clear(work: () => Promise<unknown>) {
    this.clearing = this.clearing.then(work).catch(() => {})
  }
  /** Settles once what was asked to go is gone. */
  cleared() {
    return this.clearing
  }
}
