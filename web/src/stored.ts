// MC-546: the replies of the account's computers kept in this browser, so a computer opens with what it last sent while the
// connection is made. Database `mighty-web-cache`; docs/web-client.md says what is kept, for how long and what the encryption is
// worth. The key is this browser's own and not exportable (as identity.ts keeps its keys); the page can use it, nothing can read it out.
import type { Bots } from './botData'
import type { Flow } from './flowData'
import type { Computer, Session, State } from './protocol'
import type { Detail } from './sessions'
import { digest } from './identity'
import { kindOf, type Kept, type Kind } from './shelf'

/** Another format is never read; what is kept in it is deleted. */
export const FORMAT = 1
export const LIMITS = {
  /** Panes' conversations and flows per computer; the ones not opened for longest go first. */
  pane: 20,
  flow: 10,
  /** Bytes of one record before encryption (a reply is never over 1 MiB), and of all records together. */
  record: 1024 * 1024,
  total: 24 * 1024 * 1024,
  /** Milliseconds since the computer sent it. */
  age: 30 * 86_400_000,
}

type Key = { id: string; key: CryptoKey }
/** What is known of a record without opening it: no path, title or name. */
type Entry = {
  id: string
  format: number
  key: string
  account: string
  serverId: string
  publicKey: string
  kind: Kind
  pane?: string
  at: number
  used: number
  size: number
}
type Body = { iv: Uint8Array<ArrayBuffer>; data: ArrayBuffer }
const stores = ['keys', 'entries', 'bodies']

function open() {
  return new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('mighty-web-cache', 1)
    request.onupgradeneeded = () => {
      request.result.createObjectStore('keys')
      request.result.createObjectStore('entries', { keyPath: 'id' })
      request.result.createObjectStore('bodies')
    }
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error)
  })
}
/** One transaction over the whole store: what `work` checks and what it changes cannot come apart. */
async function change<T = void>(work: (at: Record<'keys' | 'entries' | 'bodies', IDBObjectStore>, done: (value: T) => void) => void) {
  const db = await open()
  try {
    return await new Promise<T | undefined>((resolve, reject) => {
      const tx = db.transaction(stores, 'readwrite')
      let value: T | undefined
      tx.oncomplete = () => resolve(value)
      tx.onabort = () => reject(tx.error)
      work(
        { keys: tx.objectStore('keys'), entries: tx.objectStore('entries'), bodies: tx.objectStore('bodies') },
        (result) => (value = result),
      )
    })
  } finally {
    db.close()
  }
}
function read<T>(request: IDBRequest, then: (value: T) => void) {
  request.onsuccess = () => then(request.result as T)
}
/** Deletes the records `which` names, with their contents. */
function sweep({ entries, bodies }: Record<'entries' | 'bodies', IDBObjectStore>, which: (entry: Entry) => boolean) {
  read<Entry[]>(entries.getAll(), (all) => {
    for (const { id } of all.filter(which)) {
      entries.delete(id)
      bodies.delete(id)
    }
  })
}

/** `at` in the future is no age this browser gave. */
const old = (at: number) => !(at > Date.now() - LIMITS.age && at < Date.now() + 86_400_000)
const usable = (kept: Key | undefined): kept is Key =>
  typeof kept?.id === 'string' && kept.key instanceof CryptoKey && !kept.key.extractable && kept.key.algorithm.name === 'AES-GCM'
const text = new TextEncoder()
const hash = (...parts: string[]) => digest(text.encode(JSON.stringify(parts)))

/** The signed-in account's records, with its key; a new one when the last was deleted. Everything of another account goes. */
export async function openRecords(account: string): Promise<Records> {
  const kept = await change<Key>(({ keys }, done) => read(keys.get(account), done))
  const fresh = usable(kept)
    ? undefined
    : { id: crypto.randomUUID(), key: await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']) }
  const key = await change<Key>((at, done) =>
    read<Key | undefined>(at.keys.get(account), (now) => {
      // Another tab may have made one meanwhile: both use that.
      const own = usable(now) ? now : (fresh ?? kept)
      if (!own) return
      if (own !== now) at.keys.put(own, account)
      read<IDBValidKey[]>(at.keys.getAllKeys(), (ids) => ids.forEach((id) => id !== account && at.keys.delete(id)))
      sweep(at, (entry) => entry.account !== account || entry.key !== own.id || entry.format !== FORMAT || old(entry.at))
      done(own)
    }),
  )
  if (!key) throw new Error('no key')
  return new Records(account, key)
}

/** Nobody is signed in here. */
export async function forgetAll() {
  await change(({ keys, entries, bodies }) => [keys, entries, bodies].forEach((store) => store.clear()))
}

/** Sign-out of an account whose records did not open in this page. */
export async function forgetAccount(account: string) {
  await change((at) => {
    at.keys.delete(account)
    sweep(at, (entry) => entry.account === account)
  })
}

export class Records {
  /** Set once the key is gone, from here or by another tab's sign-out. This account's data is then neither read nor written. */
  private gone = false
  private machines?: ReadonlySet<string>
  constructor(
    private account: string,
    private key: Key,
  ) {}

  private id = (host: Computer, path: string) => hash(this.account, host.serverId, host.publicKey, path)
  private pane = (host: Computer, pane: string) => hash('pane', this.account, host.serverId, pane)
  /** Bound to each record, so it cannot be read as another computer's, another screen's or a later one. */
  private bound = (host: Computer, path: string, at: number) =>
    text.encode(JSON.stringify(['mighty-web-cache', FORMAT, this.account, host.serverId, host.publicKey, path, at]))
  /** `work`, only while the key is the one these records were opened with. */
  private mine<T = void>(work: Parameters<typeof change<T>>[0]) {
    return change<T>((at, done) =>
      read<Key | undefined>(at.keys.get(this.account), (now) => {
        if (now?.id !== this.key.id) this.gone = true
        else work(at, done)
      }),
    )
  }

  async get(host: Computer, path: string): Promise<Kept<unknown> | undefined> {
    if (this.gone) return undefined
    const id = await this.id(host, path)
    const found = await this.mine<{ entry: Entry; body?: Body }>(({ entries, bodies }, done) =>
      read<Entry | undefined>(entries.get(id), (entry) => {
        if (!entry) return
        entries.put({ ...entry, used: Date.now() })
        read<Body | undefined>(bodies.get(id), (body) => done({ entry, body }))
      }),
    )
    if (!found || this.gone) return undefined
    const { entry, body } = found
    try {
      if (!body || entry.format !== FORMAT || old(entry.at)) throw new Error('unusable')
      const plain = await crypto.subtle.decrypt(
        { name: 'AES-GCM', iv: body.iv, additionalData: this.bound(host, path, entry.at) },
        this.key.key,
        body.data,
      )
      const data: unknown = JSON.parse(new TextDecoder().decode(plain))
      // The key may have gone while it was opened.
      return this.gone ? undefined : { at: entry.at, data }
    } catch {
      await this.remove(host, path, entry.at)
      return undefined
    }
  }
  /** Keeps a reply, without what a person could still be asked to answer. `alive` is asked again as it is written. */
  async put(host: Computer, path: string, data: unknown, at: number, alive: () => boolean) {
    const what = kindOf(path)
    const wanted = () => !this.gone && alive() && this.machines?.has(host.serverId + host.publicKey) !== false
    if (!what || !wanted()) return
    const plain = text.encode(JSON.stringify(settled(path, data)))
    if (plain.length > LIMITS.record) return
    const iv = crypto.getRandomValues(new Uint8Array(12))
    const [id, pane, sealed] = await Promise.all([
      this.id(host, path),
      what.pane === undefined ? undefined : this.pane(host, what.pane),
      crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: this.bound(host, path, at) }, this.key.key, plain),
    ])
    const { serverId, publicKey } = host
    const { account } = this
    const entry: Entry = {
      ...{ id, format: FORMAT, key: this.key.id, account, serverId, publicKey, kind: what.kind, pane },
      ...{ at, used: Date.now(), size: sealed.byteLength },
    }
    await this.mine((stores) => {
      if (!wanted()) return
      read<Entry[]>(stores.entries.getAll(), (all) => {
        // Another tab stored a later reply; one from the future is only a clock that was set back.
        if (all.some((row) => row.id === id && row.at > at && row.at <= Date.now())) return
        const others = all.filter((row) => row.id !== id).sort((a, b) => b.used - a.used)
        const limit = what.kind === 'base' ? Infinity : LIMITS[what.kind]
        let count = 1
        let total = entry.size
        const over = new Set<string>()
        for (const row of others) {
          const same = row.kind === what.kind && row.serverId === serverId
          if ((same && ++count > limit) || total + row.size > LIMITS.total) over.add(row.id)
          else total += row.size
        }
        for (const row of over) {
          stores.entries.delete(row)
          stores.bodies.delete(row)
        }
        stores.entries.put(entry)
        stores.bodies.put({ iv, data: sealed } satisfies Body, id)
      })
    })
  }
  /** Deletes one record, unless a newer one took its place. */
  async remove(host: Computer, path: string, at: number) {
    const id = await this.id(host, path)
    await this.mine((stores) => sweep(stores, (entry) => entry.id === id && entry.at === at))
  }
  async drop(host: Computer) {
    await this.mine((stores) => sweep(stores, (entry) => entry.serverId === host.serverId))
  }
  async prune(host: Computer, panes: ReadonlySet<string>, capabilities: readonly string[]) {
    const seen = new Set(await Promise.all([...panes].map((pane) => this.pane(host, pane))))
    const closed = new Set(
      await Promise.all(['bots', 'loops'].filter((name) => !capabilities.includes(name)).map((name) => this.id(host, '/m1/' + name))),
    )
    const flow = capabilities.includes('flow')
    await this.mine((stores) =>
      sweep(
        stores,
        (entry) =>
          entry.serverId === host.serverId &&
          ((entry.pane !== undefined && !seen.has(entry.pane)) || closed.has(entry.id) || (entry.kind === 'flow' && !flow)),
      ),
    )
  }
  /** The account's computers as the account server lists them now. */
  async known(computers: readonly Computer[]) {
    const machines = (this.machines = new Set(computers.map((host) => host.serverId + host.publicKey)))
    await this.mine((stores) => sweep(stores, (entry) => !machines.has(entry.serverId + entry.publicKey)))
  }
  /** Sign-out: the key and every record. A key made since, by another tab's new sign-in, is that sign-in's. */
  async forget() {
    this.gone = true
    await this.mine((stores) => {
      stores.keys.delete(this.account)
      sweep(stores, (entry) => entry.account === this.account)
    })
  }
}

// ---- what is left out ----
// A request to answer is only true while the computer waits for it. Kept, it would be read, or answered, after it was settled.
const tones = { completed: 'done', error: 'err', stopped: 'stop', idle: 'idle', running: 'run' } as const
function calm({ hostOnly: _, waiting: _waiting, ...session }: Session): Session {
  const asked = session.pendingPermissions + session.pendingQuestions > 0 || session.row?.tone === 'wait'
  const { row } = session
  return {
    ...session,
    pendingPermissions: 0,
    pendingQuestions: 0,
    // Its last words may be the question itself.
    preview: asked ? undefined : session.preview,
    row: row && {
      ...row,
      wait: undefined,
      ...(asked ? { tone: tones[session.status], meta: row.agentLabel ?? session.provider } : {}),
      child: row.child?.tone === 'wait' ? { ...row.child, word: '', tone: 'idle' } : row.child,
    },
  }
}
function settled(path: string, data: unknown): unknown {
  if (path === '/m1/state') {
    const state = data as State
    return { ...state, sessions: state.sessions.map(calm) }
  }
  if (path === '/m1/bots') {
    const { bots, ...rest } = data as Bots
    return { ...rest, approvals: [], bots: bots.map((bot) => (bot.state === 'needsYou' ? { ...bot, state: 'idle', detail: undefined } : bot)) }
  }
  if (path === '/m1/info' || path === '/m1/loops') return data
  // The flow's reader drops the frame's version (flowData.ts); a stored one is read like the computer's.
  if (kindOf(path)?.kind === 'flow') return { protocol: 1, ...(data as Flow) }
  const detail = data as Detail
  return { ...detail, session: calm(detail.session), permissions: [], hostOnly: false }
}
