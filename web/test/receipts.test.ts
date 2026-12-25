import { afterEach, expect, test, vi } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { Desk } from '../src/desk'
import { Receipts } from '../src/receipts'
import { computer, Failure, type ConnectionEvents, type Pipe } from '../src/protocol'
import { z } from 'zod'

afterEach(() => vi.unstubAllGlobals())
const mac = computer.parse(fixture.computers[0])
const win = computer.parse(fixture.computers[1])
function online(desk: Desk) {
  const view = desk.snapshot()
  if (view.kind !== 'online') throw new Error('not online')
  return view
}

test('a dropped reply stores only an opaque lookup, reload queries this device on this computer and never retries work', async () => {
  const storage = new Map<string, string>()
  vi.stubGlobal('sessionStorage', {
    getItem: (key: string) => storage.get(key),
    setItem: (key: string, v: string) => storage.set(key, v),
    removeItem: (key: string) => storage.delete(key),
  })
  const paths: string[] = []
  let current = 'device-a',
    id = ''
  const connect = async (_: unknown, events: ConnectionEvents): Promise<Pipe> => ({
    device: current,
    close() {},
    async request(method, path, body) {
      paths.push(method + ' ' + path)
      if (method === 'POST') {
        id = z.object({ actionId: z.uuidv4() }).parse(body).actionId
        events.closed(new Failure('offline'))
        throw new Failure('offline')
      }
      if (path.endsWith('/info')) return fixture.info
      if (path.endsWith('/state')) return fixture.state
      expect(path).toBe('/m1/requests/' + id)
      return { state: 'accepted', runId: 'run-1', status: 202 }
    },
  })
  const desk = new Desk(connect)
  await desk.select(mac)
  const old = online(desk)
  await expect(desk.command(old, '/m1/sessions/s1/submit', { text: 'private message' })).rejects.toMatchObject({
    reason: 'unknown',
  })
  // MC-546: the screens stay, and the warning with them.
  expect(desk.snapshot()).toMatchObject({ kind: 'stored', link: { problem: 'offline' }, unconfirmed: true })
  expect(storage.size).toBe(1)
  expect([...storage.values()].join()).not.toContain('private message')
  const reloaded = new Desk(connect)
  await reloaded.select(win)
  expect(online(reloaded).receipts).toEqual([])
  current = 'device-b'
  await reloaded.select(mac)
  expect(online(reloaded).receipts).toEqual([])
  current = 'device-a'
  await reloaded.select(mac)
  expect(online(reloaded).receipts).toMatchObject([{ actionId: id, state: 'accepted', runId: 'run-1' }])
  await expect(desk.command(old, '/m1/sessions/s1/submit', {})).rejects.toMatchObject({ reason: 'offline' })
  expect(paths.filter((p) => p.includes('/requests/'))).toHaveLength(1)
  expect(paths.filter((p) => p.startsWith('POST'))).toHaveLength(1)
  expect(storage.size).toBe(0)
})

test('revision reversal rechecks capabilities and invalidates details while equal notifications do no work', async () => {
  let notify: ConnectionEvents['notify'] = () => {}
  let version = 4
  const paths: string[] = []
  const desk = new Desk(async (_, events) => {
    notify = events.notify
    return {
      close() {},
      request: async (_, path) => {
        paths.push(path)
        if (path.endsWith('/info')) return { ...fixture.info, access: { read: true, execute: false, respond: false } }
        return { ...fixture.state, revision: version }
      },
    }
  })
  await desk.select(mac)
  notify({ scope: 'state', revision: 4 })
  expect(paths).toHaveLength(2)
  version = 6
  notify({ scope: 'state', revision: 6 })
  await vi.waitFor(() => expect(online(desk).data.revision).toBe(6))
  expect(online(desk).refresh).toBe(0)
  version = 1
  notify({ scope: 'state', revision: 1 })
  await vi.waitFor(() => expect(online(desk).refresh).toBe(1))
  await expect(desk.command(online(desk), '/m1/sessions/s1/stop', {})).rejects.toMatchObject({ reason: 'denied' })
  expect(paths).toEqual(['/m1/info', '/m1/state', '/m1/state', '/m1/info', '/m1/state'])
})
test('an old selection can neither send a command nor update a detail during A → B → A', async () => {
  const answer = Promise.withResolvers<unknown>()
  const desk = new Desk(async () => ({
    close() {},
    request: async (_, path) =>
      path.endsWith('/info') ? fixture.info : path.endsWith('/state') ? fixture.state : answer.promise,
  }))
  await desk.select(mac)
  const original = online(desk)
  const read = desk.read(original, '/m1/sessions/s1', z.string())
  await desk.select(win)
  await desk.select(mac)
  answer.resolve('old secret')
  await expect(read).rejects.toMatchObject({ reason: 'gone' })
  await expect(desk.command(original, '/m1/sessions/s1/stop', {})).rejects.toMatchObject({ reason: 'offline' })
})

test('signing out wipes the lookups of every computer this tab used, and nothing else (MC-514)', async () => {
  const storage = new Map<string, string>([['mighty-web-theme', 'dark']])
  vi.stubGlobal('sessionStorage', {
    get length() {
      return storage.size
    },
    key: (index: number) => [...storage.keys()][index] ?? null,
    getItem: (key: string) => storage.get(key) ?? null,
    setItem: (key: string, v: string) => storage.set(key, v),
    removeItem: (key: string) => storage.delete(key),
  })
  storage.set('mighty-web-request-' + win.serverId + '-other', JSON.stringify([{ actionId: crypto.randomUUID(), at: Date.now() }]))
  const device = 'D3v1ceIdOfThisBrowserKeyD3v1ceIdOfThisBrows'
  const connect = async (_: unknown, events: ConnectionEvents): Promise<Pipe> => ({
    device,
    close() {},
    async request(method, path) {
      if (method === 'POST') {
        events.closed(new Failure('offline'))
        throw new Failure('offline')
      }
      if (path.endsWith('/info')) return fixture.info
      return fixture.state
    },
  })
  const desk = new Desk(connect)
  await desk.select(mac)
  await expect(desk.command(online(desk), '/m1/sessions/s1/submit', { text: 'x' })).rejects.toBeTruthy()
  expect(storage.has('mighty-web-request-' + mac.serverId + '-' + device)).toBe(true)
  // Sign-out: AccountPanel's clear() disconnects, App's onClear forgets.
  desk.disconnect()
  desk.drafts.set(mac.serverId + ' /m1/sessions/s1/submit', { text: 'unsent words' })
  desk.forget()
  expect(desk.drafts.size).toBe(0)
  expect([...storage.keys()]).toEqual(['mighty-web-theme'])
  // The memory copy went too: the same computer again shows no lookup left from the account.
  await desk.select(mac)
  expect(online(desk).receipts).toEqual([])
})

test('a request the computer failed on is looked up, not taken as refused', async () => {
  const lookup = Promise.withResolvers<unknown>()
  const paths: string[] = []
  const desk = new Desk(async () => ({
    close() {},
    async request(method, path) {
      paths.push(path)
      if (method === 'POST') throw new Failure('failed', 500)
      return path.endsWith('/info') ? fixture.info : path.endsWith('/state') ? fixture.state : lookup.promise
    },
  }))
  await desk.select(mac)
  const failed = (await desk.command(online(desk), '/m1/sessions/s1/submit', { text: 'x' }).catch((error) => error)) as Failure
  expect(failed).toMatchObject({ reason: 'unknown' })
  expect(online(desk).receipts).toEqual([{ actionId: failed.actionId, state: 'unknown' }])
  await vi.waitFor(() => expect(paths.at(-1)).toBe('/m1/requests/' + failed.actionId))
})

test('a reply that comes after another computer was chosen stays unknown until it is looked up there', async () => {
  const reply = Promise.withResolvers<unknown>()
  const lookups: string[] = []
  const desk = new Desk(async () => ({
    device: 'd',
    close() {},
    async request(method, path) {
      if (method === 'POST') return reply.promise
      if (path.startsWith('/m1/requests/')) lookups.push(path)
      return path.endsWith('/info') ? fixture.info : path.endsWith('/state') ? fixture.state : { state: 'accepted' }
    },
  }))
  await desk.select(mac)
  const command = desk.command(online(desk), '/m1/sessions/s1/submit', { text: 'x' }).catch((error) => error)
  await desk.select(win)
  reply.resolve({ accepted: 'started' })
  const late = (await command) as Failure
  expect(late).toMatchObject({ reason: 'unknown' })
  expect(lookups).toEqual([])
  await desk.select(mac)
  expect(lookups).toEqual(['/m1/requests/' + late.actionId])
})

test('with 64 requests unanswered no other one is sent', () => {
  const receipts = new Receipts()
  for (let i = 0; i < 64; i++) receipts.start('key')
  expect(() => receipts.start('key')).toThrow('busy')
  expect(receipts.entries('key')).toHaveLength(64)
})
