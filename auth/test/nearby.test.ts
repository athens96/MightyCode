import assert from 'node:assert/strict'
import { once } from 'node:events'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import test, { type TestContext } from 'node:test'
import { z } from 'zod'
import { Devices, linkCode, shortCode } from '../src/devices.ts'
import { accountServer } from '../src/server.ts'
import { digest, minute, random, Store } from '../src/store.ts'
import { answer, begin, computer } from './host.ts'
import { authenticator, signingPair } from './passkey.ts'

const origin = 'https://desk.example.test'
const home = '192.0.2.10',
  away = '198.51.100.7'
const nearby = z.strictObject({
  now: z.number(),
  computers: z.array(
    z.strictObject({
      ticket: z.string(),
      name: z.string(),
      platform: z.string(),
      fingerprint: z.string(),
      expires: z.number(),
    }),
  ),
})
const begun = z.object({ code: z.string(), attempt: z.string() })

test('a short code is 8 Crockford base32 characters, most significant bits first (MC-510)', () => {
  assert.equal(shortCode(Buffer.alloc(5)), '00000000')
  assert.equal(shortCode(Buffer.alloc(5, 0xff)), 'ZZZZZZZZ')
  assert.equal(shortCode(Buffer.from('0123456789', 'hex')), '04HMASW9')
  for (let i = 0; i < 200; i++) assert.match(shortCode(), /^[0-9A-HJKMNP-TV-Z]{8}$/)
  for (const code of ['04HMASW9', '0123456789AB']) assert.ok(linkCode.safeParse(code).success, code)
  for (const code of ['04HM-ASW9', '04hmasw9', '04HMASWO', '04HMASWI', '04HMASWL', '04HMASWU', '0123456789A', 'G123456789AB'])
    assert.equal(linkCode.safeParse(code).success, false, code)
})

test('an app that asks for a short code gets one that inspects and confirms; others keep 12 hex digits', (t) => {
  const db = new Store(':memory:')
  t.after(() => db.db.close())
  const devices = new Devices(db, signingPair().privateKey, origin)
  db.run('INSERT INTO accounts VALUES(?,?,?,?,?)', 'a'.repeat(43), random(), random(), random(), 0)
  const session = db.authenticate(db.start('a'.repeat(43)).access)
  const secret = digest(random())
  const old = begin(devices, computer(), digest(random()))
  assert.match(old.code, /^[0-9A-F]{12}$/)
  const short = begin(devices, computer('Short'), secret, { short: true })
  assert.match(short.code, /^[0-9A-HJKMNP-TV-Z]{8}$/)
  assert.equal(db.one('SELECT codeHash FROM linking WHERE attempt=?', short.attempt)?.codeHash, digest(short.code))
  const host = devices.inspect(short.code)
  assert.equal(host.name, 'Short')
  devices.confirm(session, short.code, host.fingerprint)
  assert.equal(devices.poll(short.attempt, secret).pending, false)
  devices.confirm(session, old.code, devices.inspect(old.code).fingerprint)
})

async function serve(t: TestContext) {
  let seconds = 1_800_000_000
  const db = new Store(':memory:', () => seconds)
  const api = accountServer({ store: db, origin, key: signingPair().privateKey, trustProxy: true, passkeySignup: true })
  api.listen(0, '127.0.0.1')
  await once(api, 'listening')
  t.after(() => {
    api.closeAllConnections()
    api.close()
    db.db.close()
  })
  const address = api.address()
  assert.ok(address && typeof address === 'object')
  const url = 'http://127.0.0.1:' + address.port
  /** A browser or, with a bearer, a computer, asking from the network client `ip`. */
  function client(ip: string, bearer?: string) {
    const cookies = new Map<string, string>()
    async function post(path: string, body: unknown = {}, status = 200) {
      const headers: Record<string, string> = { 'Content-Type': 'application/json', 'X-Real-IP': ip }
      if (bearer) headers.Authorization = 'Bearer ' + bearer
      else
        Object.assign(headers, {
          Origin: origin,
          'X-Mighty-Web': '1',
          Cookie: [...cookies].map(([k, v]) => k + '=' + v).join('; '),
        })
      const res = await fetch(url + '/api/' + path, { method: 'POST', headers, body: JSON.stringify(body) })
      const result: unknown = await res.json()
      assert.equal(res.status, status, path + ' ' + JSON.stringify(result))
      for (const value of res.headers.getSetCookie()) {
        const [key, content] = value.split(';')[0]?.split('=') ?? []
        if (key) cookies.set(key, content ?? '')
      }
      return result
    }
    async function register() {
      const passkey = authenticator(origin)
      await post('register', passkey.register(await post('register/options')))
      return z.object({ account: z.string() }).parse(await post('profile')).account
    }
    return { post, register }
  }
  /** A computer that begins linking from `ip`. */
  async function start(ip: string, name: string, short = true) {
    const bearer = random()
    const host = client(ip, bearer)
    const { machine, privateKey } = computer(name)
    const challenge = z.object({ nonce: z.string(), key: z.string() }).parse(await host.post('host/challenge'))
    const body = answer(origin, machine, privateKey, digest(bearer), challenge)
    const { code, attempt } = begun.parse(await host.post('host/begin', short ? { ...body, short: true } : body))
    return { host, machine, code, attempt }
  }
  return { db, client, start, advance: (delta: number) => (seconds += delta) }
}

test('a browser sees only the computers its own network client began, unexpired and untaken, 3 newest first', async (t) => {
  const { client, start, advance } = await serve(t)
  const me = client(home),
    stranger = client(away)
  await me.register()
  await stranger.register()
  assert.deepEqual(nearby.parse(await me.post('link/nearby')).computers, [])
  for (const name of ['One', 'Two', 'Three', 'Four']) {
    await start(home, name, name !== 'Two')
    advance(1)
  }
  await start(away, 'Elsewhere')
  const mine = nearby.parse(await me.post('link/nearby'))
  assert.deepEqual(
    mine.computers.map((c) => c.name),
    ['Four', 'Three', 'Two'],
  )
  assert.equal(mine.now, 1_800_000_004)
  assert.equal(mine.computers[0]?.expires, 1_800_000_003 + 5 * minute)
  assert.doesNotMatch(JSON.stringify(mine), /serverId|publicKey|code|attempt/)
  assert.deepEqual(
    nearby.parse(await stranger.post('link/nearby')).computers.map((c) => c.name),
    ['Elsewhere'],
  )
  // The body must be empty, and the route needs a session.
  await me.post('link/nearby', { client: away }, 400)
  await client(home).post('link/nearby', {}, 401)
  advance(5 * minute)
  assert.deepEqual(nearby.parse(await me.post('link/nearby')).computers, [])
  // An IPv6 client counts by its /64, as the rate limits do.
  await start('2001:db8:1:2::5', 'Six')
  const six = client('2001:db8:1:2:aaaa::9')
  await six.register()
  assert.deepEqual(
    nearby.parse(await six.post('link/nearby')).computers.map((c) => c.name),
    ['Six'],
  )
})

test('a computer is claimed only from the client that began it, with its fingerprint, and then links', async (t) => {
  const { client, start } = await serve(t)
  const me = client(home),
    stranger = client(away)
  const account = await me.register()
  await stranger.register()
  const { host, machine, attempt } = await start(home, 'Studio')
  const [found] = nearby.parse(await me.post('link/nearby')).computers
  assert.ok(found)
  // Someone elsewhere who learned the ticket cannot take it.
  await stranger.post('link/claim', { ticket: found.ticket, fingerprint: found.fingerprint }, 404)
  await me.post('link/claim', { ticket: random(), fingerprint: found.fingerprint }, 404)
  await me.post('link/claim', { ticket: found.ticket, fingerprint: random() }, 409)
  await me.post('link/claim', { ticket: found.ticket, fingerprint: found.fingerprint, code: 'x' }, 400)
  assert.deepEqual(await host.post('host/poll', { attempt }), { pending: true })
  const claimed = await me.post('link/claim', { ticket: found.ticket, fingerprint: found.fingerprint })
  assert.deepEqual(claimed, {
    serverId: machine.serverId,
    name: 'Studio',
    platform: 'darwin',
    publicKey: machine.publicKey,
    fingerprint: found.fingerprint,
  })
  await me.post('link/claim', { ticket: found.ticket, fingerprint: found.fingerprint }, 404)
  assert.deepEqual(nearby.parse(await me.post('link/nearby')).computers, [])
  const linked = z.object({ pending: z.literal(false), account: z.string() }).parse(await host.post('host/poll', { attempt }))
  assert.equal(linked.account, account)
  const profile = z.object({ computers: z.array(z.object({ serverId: z.string() })) }).parse(await me.post('profile'))
  assert.deepEqual(
    profile.computers.map((c) => c.serverId),
    [machine.serverId],
  )
})

test('a claim refuses a computer this account has under another key (MC-469)', async (t) => {
  const { client, start } = await serve(t)
  const me = client(home)
  await me.register()
  const real = await start(home, 'Real')
  const [first] = nearby.parse(await me.post('link/nearby')).computers
  assert.ok(first)
  await me.post('link/claim', { ticket: first.ticket, fingerprint: first.fingerprint })
  await real.host.post('host/poll', { attempt: real.attempt })
  // Another key under the same serverId, begun from the same network.
  const bearer = random()
  const fake = client(home, bearer)
  const { machine, privateKey } = computer('Real')
  const challenge = z.object({ nonce: z.string(), key: z.string() }).parse(await fake.post('host/challenge'))
  const body = answer(origin, { ...machine, serverId: real.machine.serverId }, privateKey, digest(bearer), challenge)
  await fake.post('host/begin', { ...body, serverId: real.machine.serverId, short: true })
  const [bait] = nearby.parse(await me.post('link/nearby')).computers
  assert.ok(bait)
  await me.post('link/claim', { ticket: bait.ticket, fingerprint: bait.fingerprint }, 409)
})

test('an account waiting for approval may not see or claim nearby computers (MC-509)', async (t) => {
  const { db, client, start } = await serve(t)
  const me = client(home)
  const account = await me.register()
  await start(home, 'Studio')
  const [found] = nearby.parse(await me.post('link/nearby')).computers
  assert.ok(found)
  db.run("UPDATE members SET status='pending' WHERE account=?", account)
  await me.post('link/nearby', {}, 403)
  await me.post('link/claim', { ticket: found.ticket, fingerprint: found.fingerprint }, 403)
})

test('a short code works through the routes, and a 12-hex code from an older app still does', async (t) => {
  const { client, start } = await serve(t)
  const me = client(away)
  await me.register()
  for (const short of [true, false]) {
    const { host, code, attempt } = await start(home, short ? 'New' : 'Old', short)
    assert.match(code, short ? /^[0-9A-HJKMNP-TV-Z]{8}$/ : /^[0-9A-F]{12}$/)
    await me.post('link/inspect', { code: code.toLowerCase() }, 400)
    const { fingerprint } = z.object({ fingerprint: z.string() }).parse(await me.post('link/inspect', { code }))
    await me.post('link/confirm', { code, fingerprint })
    assert.equal(z.object({ pending: z.boolean() }).parse(await host.post('host/poll', { attempt })).pending, false)
  }
})

test('a database from before 0.8.10 gets the client and ticket of a code, and keeps its codes', (t) => {
  const folder = mkdtempSync(join(tmpdir(), 'mighty-linking-'))
  t.after(() => rmSync(folder, { recursive: true, force: true }))
  const file = join(folder, 'old.sqlite')
  const old = new DatabaseSync(file)
  old.exec(`CREATE TABLE accounts(
     id TEXT PRIMARY KEY, recovery TEXT UNIQUE NOT NULL,
     passkey TEXT UNIQUE NOT NULL, publicKey TEXT NOT NULL, counter INTEGER NOT NULL) STRICT;
    CREATE TABLE linking(
     codeHash TEXT PRIMARY KEY, attempt TEXT UNIQUE NOT NULL, serverId TEXT NOT NULL,
     name TEXT NOT NULL, platform TEXT NOT NULL, publicKey TEXT NOT NULL, secretHash TEXT NOT NULL,
     expires INTEGER NOT NULL, account TEXT REFERENCES accounts(id) ON DELETE CASCADE) STRICT;
    INSERT INTO linking VALUES('hash','attempt','${'c'.repeat(64)}','Mac','darwin','key','secret',4000000000,NULL);`)
  old.close()
  for (let open = 0; open < 2; open++) {
    const db = new Store(file)
    try {
      const columns = db.all('PRAGMA table_info(linking)').map((c) => c.name)
      assert.deepEqual(columns.slice(-2), ['client', 'ticket'])
      assert.equal(columns.length, 11)
      assert.ok(db.one("SELECT 1 FROM sqlite_master WHERE type='index' AND name='linking_ticket'"))
      assert.equal(db.all('SELECT * FROM linking WHERE attempt=? AND client IS NULL', 'attempt').length, 1)
      const devices = new Devices(db, signingPair().privateKey, origin)
      assert.deepEqual(devices.nearby(digest('anyone')).computers, [])
      begin(devices, computer(), digest(random()), { client: digest('here'), short: true })
      assert.equal(devices.nearby(digest('here')).computers.length, 1)
      db.run('DELETE FROM linking WHERE client IS NOT NULL')
    } finally {
      db.db.close()
    }
  }
})
