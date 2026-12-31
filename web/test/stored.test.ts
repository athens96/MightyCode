// MC-546: what this browser keeps of a computer: who may read it, what is left out, how much stays, and that what was deleted stays so.
import { IDBFactory } from 'fake-indexeddb'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { computer, info, state, type Computer, type State } from '../src/protocol'
import { detail } from '../src/sessions'
import { SAVE_FIRST, Shelf, Stock } from '../src/shelf'
import { FORMAT, forgetAll, LIMITS, openRecords, type Records } from '../src/stored'

const [mac, pc] = computer.array().parse(fixture.computers) as [Computer, Computer]
const account = 'a'.repeat(43)
const other = 'b'.repeat(43)
const live = () => true
const now = state.parse(fixture.state)
const pane = '/m1/sessions/s1'
const reply = { protocol: 1, revision: 1, session: fixture.state.sessions[0], entries: [], permissions: [], queued: [] }

const limits = { ...LIMITS }
beforeEach(() => vi.stubGlobal('indexedDB', new IDBFactory()))
afterEach(() => {
  Object.assign(LIMITS, limits)
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

/** The database itself, as a person with the browser's developer tools sees it. */
async function database<T>(work: (tx: IDBTransaction) => IDBRequest<T> | undefined): Promise<T | undefined> {
  const db = await new Promise<IDBDatabase>((resolve) => {
    const request = indexedDB.open('mighty-web-cache', 1)
    request.onsuccess = () => resolve(request.result)
  })
  const tx = db.transaction([...db.objectStoreNames], 'readwrite')
  const request = work(tx)
  await new Promise((done) => (tx.oncomplete = done))
  db.close()
  return request?.result
}
type Row = Record<string, unknown> & { id: string; at: number; used: number }
const rows = async () => (await database<Row[]>((tx) => tx.objectStore('entries').getAll()))!
const bodies = async () => (await database((tx) => tx.objectStore('bodies').getAllKeys()))!.length
const keys = async () => (await database((tx) => tx.objectStore('keys').getAllKeys()))!
const edit = (id: string, more: object) =>
  database((tx) => {
    const store = tx.objectStore('entries')
    const get = store.get(id)
    get.onsuccess = () => store.put({ ...get.result, ...more })
    return undefined
  })

async function filled() {
  const records = await openRecords(account)
  await records.put(mac, '/m1/state', now, Date.now(), live)
  return records
}

test('a reply comes back as it was sent, encrypted anew each time with a key nobody can read out', async () => {
  const records = await openRecords(account)
  // Too long to come up in random bytes (MC-596: 's1' did).
  const id = 'pane-of-this-test'
  const sent = { ...now, sessions: [{ ...now.sessions[0]!, id }] } as State
  await records.put(mac, '/m1/state', sent, Date.now(), live)
  const found = await records.get(mac, '/m1/state')
  expect(state.parse(found!.data)).toMatchObject({ workspaces: now.workspaces, sessions: [{ id }] })
  const [key] = (await database((tx) => tx.objectStore('keys').getAll())) as { key: CryptoKey }[]
  expect(key!.key).toMatchObject({ extractable: false, algorithm: { name: 'AES-GCM', length: 256 } })
  type Body = { iv: Uint8Array; data: ArrayBuffer }
  const body = async () => ((await database((tx) => tx.objectStore('bodies').getAll())) as Body[])[0]!
  const first = await body()
  expect(first.iv).toHaveLength(12)
  const at = found!.at
  await records.put(mac, '/m1/state', sent, at, live)
  const second = await body()
  expect(Buffer.from(second.iv).equals(Buffer.from(first.iv))).toBe(false)
  expect(Buffer.from(second.data).equals(Buffer.from(first.data))).toBe(false)
  // Nothing readable: no title, name, path or pane.
  const seen = JSON.stringify(await rows()) + Buffer.from(second.data).toString('latin1')
  for (const text of ['Review', 'Atlas', '/m1/', id]) expect(seen).not.toContain(text)
  // The same browser opens it again.
  expect(await (await openRecords(account)).get(mac, '/m1/state')).toBeTruthy()
})

test('requests to answer are not kept, nor a count of them', async () => {
  const records = await openRecords(account)
  const secret = 'rm -rf build'
  const asking = {
    ...now.sessions[0]!,
    pendingPermissions: 1,
    computerPermissions: 1,
    hostOnly: true,
    waiting: { total: 1 },
    preview: { kind: 'question', text: secret },
    row: { tone: 'wait', settled: false, beta: false, meta: 'Codex · ' + secret, wait: secret },
  }
  await records.put(mac, '/m1/state', { ...now, sessions: [asking] } as State, Date.now(), live)
  const permission = { id: 'p', runId: 'r', toolName: 'Bash', title: secret, summary: secret, fields: [], canAllow: true }
  const open = detail.parse({ ...reply, session: asking, permissions: [permission], hostOnly: true })
  await records.put(mac, pane, open, Date.now(), live)
  await records.put(
    mac,
    '/m1/bots',
    {
      timeZone: 'UTC',
      paused: false,
      reports: [],
      approvals: [{ id: 'a', what: secret }],
      bots: [{ id: 's1', handle: 'dev', kind: 'workspace', state: 'needsYou', detail: secret, asleep: false, schedules: [] }],
    },
    Date.now(),
    live,
  )
  const kept = await Promise.all(['/m1/state', pane, '/m1/bots'].map(async (path) => (await records.get(mac, path))!.data))
  expect(JSON.stringify(kept)).not.toContain(secret)
  const [session] = state.parse(kept[0]).sessions
  expect(session).toMatchObject({ pendingPermissions: 0, pendingQuestions: 0, status: 'running', row: { tone: 'run' } })
  expect(session).not.toHaveProperty('hostOnly')
  expect(session).not.toHaveProperty('computerPermissions')
  expect(detail.parse(kept[1]).session).not.toHaveProperty('computerPermissions')
  expect(session).not.toHaveProperty('waiting')
  expect(detail.parse(kept[1])).toMatchObject({ permissions: [], hostOnly: false, session: { pendingPermissions: 0 } })
  expect(kept[2]).toMatchObject({ approvals: [], bots: [{ state: 'idle' }] })
})

test('a record cannot be read as another computer’s, another account’s or another screen’s, nor when it was changed', async () => {
  const records = await filled()
  expect(await records.get(pc, '/m1/state')).toBeUndefined()
  expect(await records.get({ ...mac, publicKey: pc.publicKey }, '/m1/state')).toBeUndefined()
  // Its ciphertext put under another record's name does not open there.
  await records.put(pc, '/m1/state', { ...now, revision: 9 }, Date.now(), live)
  await records.put(mac, '/m1/loops', { enabled: true, loops: [] }, Date.now(), live)
  const all = await rows()
  const from = all.find((row) => row.serverId === mac.serverId)!
  const swap = async (target: string) => {
    const source = await database((tx) => tx.objectStore('bodies').get(from.id))
    await database((tx) => (tx.objectStore('bodies').put(source, target), undefined))
    // Even with the time it was bound to.
    await edit(target, { at: from.at })
  }
  const theirs = all.find((row) => row.serverId === pc.serverId)!
  await swap(theirs.id)
  expect(await records.get(pc, '/m1/state')).toBeUndefined()
  // What does not open is deleted.
  expect((await rows()).some((row) => row.id === theirs.id)).toBe(false)
  expect(await bodies()).toBe(2)

  // A changed time or a changed byte.
  const [mine] = await rows()
  await edit(mine!.id, { at: mine!.at + 1 })
  for (const path of ['/m1/state', '/m1/loops']) await records.get(mac, path)
  expect((await rows()).some((row) => row.id === mine!.id)).toBe(false)
  await records.put(mac, '/m1/state', now, Date.now(), live)
  await database((tx) => {
    const store = tx.objectStore('bodies')
    store.openCursor().onsuccess = (event) => {
      const cursor = (event.target as IDBRequest<IDBCursorWithValue | null>).result
      if (!cursor) return
      const bytes = new Uint8Array(cursor.value.data)
      bytes[3]! ^= 1
      cursor.update({ ...cursor.value, data: bytes.buffer })
      cursor.continue()
    }
    return undefined
  })
  expect(await records.get(mac, '/m1/state')).toBeUndefined()
})

test('a record over 30 days, from the future or of another format is deleted', async () => {
  const records = await openRecords(account)
  const day = 86_400_000
  await records.put(mac, '/m1/state', now, Date.now() - 29 * day, live)
  expect(await records.get(mac, '/m1/state')).toBeTruthy()
  for (const at of [Date.now() - 31 * day, Date.now() + 2 * day]) {
    await records.drop(mac)
    await records.put(mac, '/m1/state', now, at, live)
    expect(await records.get(mac, '/m1/state')).toBeUndefined()
    expect(await rows()).toEqual([])
  }
  await records.put(mac, '/m1/state', now, Date.now(), live)
  await edit((await rows())[0]!.id, { format: FORMAT + 1 })
  expect(await records.get(mac, '/m1/state')).toBeUndefined()
  expect(await rows()).toEqual([])
  // Opening the store sweeps the ones nobody asks for.
  await records.put(mac, '/m1/state', now, Date.now() - 31 * day, live)
  await records.put(mac, '/m1/info', now, Date.now(), live)
  await edit((await rows()).find((row) => row.at > Date.now() - day)!.id, { format: FORMAT + 1 })
  expect(await rows()).toHaveLength(2)
  await openRecords(account)
  expect(await rows()).toEqual([])
  expect(await bodies()).toBe(0)
})

test('a record that no longer reads as the computer’s reply is deleted', async () => {
  const records = await filled()
  const shelf = new Shelf(Promise.resolve(records), mac)
  expect((await shelf.get('/m1/state', state))!.data.sessions).toHaveLength(3)
  await records.put(mac, '/m1/state', { ...now, revision: 'four' }, Date.now(), live).catch(() => {})
  expect(await shelf.get('/m1/state', state)).toBeUndefined()
  expect(await rows()).toEqual([])
})

test('only what a screen opens with is kept: no older pages, receipts, originals or rounds', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const put = vi.fn(async () => {})
  const shelf = new Shelf(Promise.resolve({ put } as unknown as Records), mac)
  for (const path of [
    '/m1/info', '/m1/state', '/m1/bots', '/m1/loops', pane, pane + '/mighty', pane + '/mighty?view=timeline',
    pane + '/entries?before=e1&limit=50', pane + '/runs/r1', '/m1/requests/x', '/m1/loops/l/rounds', '/m1/loops/draft',
  ])
    shelf.put(path, {})
  await vi.advanceTimersByTimeAsync(SAVE_FIRST)
  expect((put.mock.calls as unknown[][]).map((call) => call[1])).toEqual([
    '/m1/info', '/m1/state', '/m1/bots', '/m1/loops', pane, pane + '/mighty', pane + '/mighty?view=timeline',
  ])
})

test('the panes not opened for longest go first, counted for each computer; a reply over the limit is not kept', async () => {
  Object.assign(LIMITS, { pane: 3, flow: 1 })
  vi.useFakeTimers({ toFake: ['Date'] })
  const records = await openRecords(account)
  const open = (id: string) => detail.parse({ ...reply, session: { ...reply.session, id } })
  const put = async (host: Computer, id: string, more = '') => {
    vi.advanceTimersByTime(1000)
    await records.put(host, '/m1/sessions/' + id + more, open(id), Date.now(), live)
  }
  await put(pc, 'p')
  for (const id of ['1', '2', '3']) await put(mac, id)
  vi.advanceTimersByTime(1000)
  await records.get(mac, '/m1/sessions/1')
  await put(mac, '4')
  await put(mac, '4', '/mighty')
  await put(mac, '3', '/mighty')
  const has = async (host: Computer, path: string) => !!(await records.get(host, '/m1/sessions/' + path))
  expect(await Promise.all(['1', '2', '3', '4', '4/mighty', '3/mighty'].map((path) => has(mac, path)))).toEqual([true, false, true, true, false, true])
  expect(await has(pc, 'p')).toBe(true)

  Object.assign(LIMITS, { record: 100 })
  await put(mac, '9')
  expect(await has(mac, '9')).toBe(false)
})

test('all records together stay under the total', async () => {
  vi.useFakeTimers({ toFake: ['Date'] })
  const records = await filled()
  const [{ size }] = (await rows()) as unknown as [{ size: number }]
  LIMITS.total = size * 2 + 10
  vi.advanceTimersByTime(1000)
  await records.put(pc, '/m1/state', now, Date.now(), live)
  vi.advanceTimersByTime(1000)
  await records.get(mac, '/m1/state')
  await records.put({ ...pc, serverId: mac.serverId.replace(/a/g, 'c') as Computer['serverId'] }, '/m1/state', now, Date.now(), live)
  expect((await rows()).map((row) => row.serverId).sort()).toEqual([mac.serverId, 'c'.repeat(64)])
  expect(await bodies()).toBe(2)
})

test('panes and features this browser no longer sees go, and other computers keep theirs', async () => {
  const records = await filled()
  const open = detail.parse(reply)
  for (const [host, path] of [[mac, pane], [mac, '/m1/sessions/s2'], [mac, pane + '/mighty'], [mac, '/m1/bots'], [mac, '/m1/loops'], [pc, '/m1/sessions/s2']] as const)
    await records.put(host, path, path === '/m1/bots' ? { bots: [], approvals: [], reports: [] } : open, Date.now(), live)
  await records.prune(mac, new Set(['s1']), ['bots'])
  const has = async (host: Computer, path: string) => !!(await records.get(host, path))
  expect(await has(mac, pane)).toBe(true)
  expect(await has(mac, '/m1/bots')).toBe(true)
  for (const path of ['/m1/sessions/s2', pane + '/mighty', '/m1/loops']) expect(await has(mac, path)).toBe(false)
  expect(await has(pc, '/m1/sessions/s2')).toBe(true)
})

test('signing out deletes the key and every record; another tab’s later write brings nothing back', async () => {
  const records = await filled()
  // Another tab of the same account, with a write on its way.
  const tab = await openRecords(account)
  await records.forget()
  await tab.put(mac, '/m1/state', now, Date.now(), live)
  expect([await keys(), await rows(), await bodies()]).toEqual([[], [], 0])
  expect(await tab.get(mac, '/m1/state')).toBeUndefined()
  // Signed in again: another key, which the old tab neither uses nor deletes.
  const again = await filled()
  await tab.put(mac, '/m1/loops', { enabled: true, loops: [] }, Date.now(), live)
  await tab.forget()
  expect(await rows()).toHaveLength(1)
  expect(await again.get(mac, '/m1/state')).toBeTruthy()
})

test('a write already encrypted when its computer is refused is not written', async () => {
  const records = await filled()
  const shelf = new Shelf(Promise.resolve(records), mac)
  const encrypt = crypto.subtle.encrypt.bind(crypto.subtle)
  const held = Promise.withResolvers<void>()
  const began = Promise.withResolvers<void>()
  const spy = vi.spyOn(crypto.subtle, 'encrypt').mockImplementation(async (...args) => {
    const sealed = await encrypt(...args)
    began.resolve()
    await held.promise
    return sealed
  })
  shelf.put('/m1/state', now)
  shelf.flush()
  await began.promise
  shelf.drop()
  await vi.waitFor(async () => expect(await rows()).toEqual([]))
  held.resolve()
  // A read waits for the shelf's writes.
  expect(await shelf.get('/m1/state', state)).toBeUndefined()
  spy.mockRestore()
  expect(await rows()).toEqual([])
})

test('an account opened after another leaves nothing of it, and no account leaves nothing at all', async () => {
  await filled()
  await openRecords(other)
  expect(await keys()).toEqual([other])
  expect(await rows()).toEqual([])
  await forgetAll()
  expect(await keys()).toEqual([])
})

test('two tabs that open the store together use one key', async () => {
  const [one, two] = await Promise.all([openRecords(account), openRecords(account)])
  await one!.put(mac, '/m1/state', now, Date.now(), live)
  expect(await two!.get(mac, '/m1/state')).toBeTruthy()
})

test('the stock follows the account’s list: a removed computer, or one with another key, loses its records', async () => {
  const stock = new Stock()
  const records = (await stock.use({ account, computers: [mac, pc] as never }))!
  for (const host of [mac, pc]) await records.put(host, '/m1/state', now, Date.now(), live)
  expect(await rows()).toHaveLength(2)
  void stock.use({ account, computers: [mac] as never })
  await vi.waitFor(async () => expect((await rows()).map((row) => row.serverId)).toEqual([mac.serverId]))
  // A tab still connected to it cannot put it back.
  await records.put(pc, '/m1/state', now, Date.now(), live)
  expect(await rows()).toHaveLength(1)
  expect(stock.shelf({ account, computers: [mac] as never }, pc)).toBeUndefined()
  expect(stock.shelf({ account, computers: [mac] as never }, { ...mac, publicKey: pc.publicKey })).toBeUndefined()
  void stock.use({ account, computers: [{ ...mac, publicKey: pc.publicKey }] as never })
  await vi.waitFor(async () => expect(await rows()).toEqual([]))

  // Signing out and in again at once: the new sign-in's key is not deleted by the old one's sign-out.
  await records.put({ ...mac, publicKey: pc.publicKey }, '/m1/state', now, Date.now(), live)
  stock.forget()
  const next = await stock.use({ account, computers: [mac] as never })
  await stock.cleared()
  expect(await rows()).toEqual([])
  await next!.put(mac, '/m1/state', now, Date.now(), live)
  expect(await next!.get(mac, '/m1/state')).toBeTruthy()
})

test('writes come together, at most once every few seconds, and a hidden tab makes none after its last', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] })
  let hidden = false
  vi.stubGlobal('document', { get visibilityState() { return hidden ? 'hidden' : 'visible' } })
  const wrote: [string, unknown][] = []
  const put = async (_: unknown, path: string, data: unknown) => void wrote.push([path, data])
  const shelf = new Shelf(Promise.resolve({ put } as unknown as Records), mac)
  for (let n = 0; n < 100; n++) {
    shelf.put(pane, n)
    await vi.advanceTimersByTimeAsync(100)
  }
  // Ten seconds of a moving pane.
  expect(wrote.length).toBeLessThanOrEqual(3)
  expect(wrote.length).toBeGreaterThanOrEqual(2)
  wrote.length = 0
  shelf.put(pane, 'last')
  hidden = true
  shelf.flush()
  shelf.put('/m1/state', 'late')
  await vi.advanceTimersByTimeAsync(60_000)
  expect(wrote).toEqual([[pane, 'last']])
  hidden = false
  shelf.wake()
  await vi.advanceTimersByTimeAsync(5000)
  expect(wrote.at(-1)).toEqual(['/m1/state', 'late'])
})

test('without IndexedDB there is nothing stored and nothing fails', async () => {
  vi.stubGlobal('indexedDB', undefined)
  const stock = new Stock()
  const shelf = stock.shelf({ account, computers: [mac] as never }, mac)!
  shelf.put('/m1/info', info.parse(fixture.info))
  shelf.flush()
  expect(await shelf.get('/m1/state', state)).toBeUndefined()
  shelf.prune(new Set(), [])
  shelf.drop()
  stock.forget()
  stock.nobody()
  await stock.cleared()
})

test('an older reply another tab still held does not replace a newer one, and a clock set back holds nothing up (MC-548)', async () => {
  const records = await openRecords(account)
  const titled = (title: string) => ({ ...now, sessions: [{ ...now.sessions[0]!, title }] })
  const title = async () => ((await records.get(mac, '/m1/state'))?.data as State).sessions[0]!.title
  const hour = 3_600_000
  await records.put(mac, '/m1/state', titled('newer'), Date.now() - hour, live)
  await (await openRecords(account)).put(mac, '/m1/state', titled('older'), Date.now() - 2 * hour, live)
  expect(await title()).toBe('newer')
  await records.put(mac, '/m1/state', titled('ahead'), Date.now() + hour, live)
  await records.put(mac, '/m1/state', titled('now'), Date.now(), live)
  expect(await title()).toBe('now')
})

test('signing out deletes what an earlier visit left, also when the store did not open in this page (MC-548)', async () => {
  await filled()
  let loads = 0
  const stock = new Stock(async () => {
    if (++loads === 1) throw new TypeError('Failed to fetch dynamically imported module')
    return import('../src/stored')
  })
  expect(await stock.use({ account, computers: [] })).toBeUndefined()
  stock.forget()
  await stock.cleared()
  expect([await rows(), await bodies(), await keys()]).toEqual([[], 0, []])
})
