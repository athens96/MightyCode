import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import test, { type TestContext } from 'node:test'
import { z } from 'zod'
import { digest, random, startServer } from './runtime.ts'
import { answer, computer } from './host.ts'
import { authenticator } from './passkey.ts'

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

async function serve(t: TestContext) {
  const { url, db, close } = await startServer(origin, { trustProxy: true })
  t.after(close)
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
    async function begin() {
      const challenge = z.object({ nonce: z.string(), key: z.string() }).parse(await host.post('host/challenge'))
      const body = answer(origin, machine, privateKey, digest(bearer), challenge)
      return begun.parse(await host.post('host/begin', short ? { ...body, short: true } : body))
    }
    return { host, machine, begin, ...(await begin()) }
  }
  return { db, client, start, advance: (delta: number) => db.prepare('UPDATE linking SET expires = expires - ?').run(delta) }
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
  const remaining = (mine.computers[0]?.expires ?? 0) - mine.now
  assert.ok(remaining > 280 && remaining < 300)
  assert.doesNotMatch(JSON.stringify(mine), /serverId|publicKey|code|attempt/)
  assert.deepEqual(
    nearby.parse(await stranger.post('link/nearby')).computers.map((c) => c.name),
    ['Elsewhere'],
  )
  // The body must be empty, and the route needs a session.
  await me.post('link/nearby', { client: away }, 400)
  await client(home).post('link/nearby', {}, 401)
  advance(300)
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

test('a browser unlink also retires this account’s pending approval before the computer can poll', async (t) => {
  const { client, start } = await serve(t)
  const me = client(home)
  await me.register()
  const pc = await start(home, 'Office')
  const other = await start(home, 'Laptop')
  async function approve(code: string) {
    const { fingerprint } = z.object({ fingerprint: z.string() }).parse(await me.post('link/inspect', { code }))
    await me.post('link/confirm', { code, fingerprint })
  }
  await approve(pc.code)
  await pc.host.post('host/poll', { attempt: pc.attempt })
  const retry = await pc.begin()
  await approve(retry.code)
  await approve(other.code)
  const target = { serverId: pc.machine.serverId }
  const stranger = client(away)
  await stranger.register()
  await stranger.post('unlink', target)
  await pc.host.post('host/sync', target)
  await me.post('unlink', target)
  await pc.host.post('host/poll', { attempt: retry.attempt }, 404)
  await pc.host.post('host/sync', target, 401)
  await other.host.post('host/poll', { attempt: other.attempt })
  const fresh = await pc.begin()
  await approve(fresh.code)
  await pc.host.post('host/poll', { attempt: fresh.attempt })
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
  db.prepare("UPDATE members SET status='pending' WHERE account=?").run(account)
  await me.post('link/nearby', {}, 403)
  await me.post('link/claim', { ticket: found.ticket, fingerprint: found.fingerprint }, 403)
})

test('a short code works through the routes, and a 12-hex code from an older app still does', async (t) => {
  const { client, start, db } = await serve(t)
  const me = client(away)
  await me.register()
  for (const short of [true, false]) {
    const { host, code, attempt } = await start(home, short ? 'New' : 'Old', short)
    assert.match(code, short ? /^[0-9A-HJKMNP-TV-Z]{8}$/ : /^[0-9A-F]{12}$/)
    assert.equal(db.prepare('SELECT codeHash FROM linking WHERE attempt=?').get(attempt)?.codeHash, digest(code))
    // An all-digit random code has no lower-case variant.
    await me.post('link/inspect', { code: 'a' + code.slice(1) }, 400)
    const { fingerprint } = z.object({ fingerprint: z.string() }).parse(await me.post('link/inspect', { code }))
    await me.post('link/confirm', { code, fingerprint })
    assert.equal(z.object({ pending: z.boolean() }).parse(await host.post('host/poll', { attempt })).pending, false)
  }
})

test('a database from before 0.8.10 gets the client and ticket of a code, and keeps its codes', async (t) => {
  const folder = mkdtempSync(join(tmpdir(), 'mighty-linking-'))
  t.after(() => rmSync(folder, { recursive: true, force: true }))
  const file = join(folder, 'old.sqlite')
  writeFileSync(file, '', { mode: 0o600, flag: 'wx' })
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
    const { db, close } = await startServer(origin, { database: file })
    try {
      const columns = db.prepare('PRAGMA table_info(linking)').all().map((c) => c.name)
      assert.deepEqual(columns.slice(-2), ['client', 'ticket'])
      assert.equal(columns.length, 11)
      assert.ok(db.prepare("SELECT 1 FROM sqlite_master WHERE type='index' AND name='linking_ticket'").get())
      assert.ok(db.prepare('SELECT * FROM linking WHERE attempt=? AND client IS NULL').get('attempt'))
    } finally {
      await close()
    }
  }
})
