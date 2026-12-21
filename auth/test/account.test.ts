import { test, type TestContext } from 'node:test'
import assert from 'node:assert/strict'
import { once } from 'node:events'
import { sign, verify } from 'node:crypto'
import { z } from 'zod'
import { accountServer } from '../src/server.ts'
import { accessLife, certificateLife, day, digest, random, Store } from '../src/store.ts'
import { answer, computer } from './host.ts'
import { authenticator, signingPair } from './passkey.ts'

const origin = 'https://desk.example.test'
const { machine, privateKey: machineKey } = computer('Test Mac')
async function fixture(t: TestContext) {
  let seconds = 1_800_000_000
  const db = new Store(':memory:', () => seconds)
  const signing = signingPair()
  const api = accountServer({ store: db, origin, key: signing.privateKey, passkeySignup: true })
  api.listen(0, '127.0.0.1')
  await once(api, 'listening')
  t.after(() => {
    api.closeAllConnections()
    api.close()
    db.db.close()
  })
  const addr = api.address()
  assert.ok(addr && typeof addr === 'object')
  const url = 'http://127.0.0.1:' + addr.port
  function client(bearer?: string) {
    const cookies = new Map<string, string>()
    async function post(path: string, body: unknown = {}, status = 200, extra: Record<string, string> = {}) {
      const headers: Record<string, string> = { 'Content-Type': 'application/json', ...extra }
      if (bearer) headers.Authorization = 'Bearer ' + bearer
      else
        Object.assign(
          headers,
          { Origin: origin, 'X-Mighty-Web': '1', Cookie: [...cookies].map(([k, v]) => k + '=' + v).join('; ') },
          extra,
        )
      const res = await fetch(url + '/api/' + path, { method: 'POST', headers, body: JSON.stringify(body) })
      const result: unknown = await res.json()
      assert.equal(res.status, status, path + ' ' + JSON.stringify(result))
      assert.equal(res.headers.get('cache-control'), 'no-store')
      for (const value of res.headers.getSetCookie()) {
        assert.match(value, /^__Host-mc-\w+=.*; Path=\/; HttpOnly; Secure; SameSite=Strict; Max-Age=\d+$/)
        const [key, content] = value.split(';')[0]?.split('=') ?? []
        if (key) cookies.set(key, content ?? '')
      }
      return result
    }
    const passkey = authenticator(origin)
    async function register(code?: string) {
      const options = await post(code ? 'recover/options' : 'register/options', code ? { code } : {})
      return z.object({ recovery: z.string() }).parse(await post('register', passkey.register(options))).recovery
    }
    return { post, passkey, register, cookies }
  }
  return {
    db,
    signing,
    client,
    url,
    advance: (delta: number) => {
      seconds += delta
    },
  }
}

test('passkeys check user, challenge and origin. Recovery is one-use and replaces the old key', async (t) => {
  const { client, db } = await fixture(t)
  const user = client()
  const recovery = await user.register()
  const account = z.object({ account: z.string() }).parse(await user.post('profile')).account
  assert.equal(db.one('SELECT recovery FROM accounts')?.recovery, digest(recovery))
  await user.post('logout')
  await user.post('profile', {}, 401)
  const signed = user.passkey.login(await user.post('login/options'))
  await user.post('login', signed)
  await user.post('login', signed, 401)
  const another = client()
  const newCode = await another.register(recovery)
  assert.notEqual(newCode, recovery)
  await user.post('profile', {}, 401)
  await user.post('recover/options', { code: recovery }, 401)
  await user.post('login', user.passkey.login(await user.post('login/options'), 2), 401)
  assert.equal(z.object({ account: z.string() }).parse(await another.post('profile')).account, account)
  const hostile = authenticator('https://different.example.test')
  await another.post('register', hostile.register(await another.post('register/options')), 401)
})

test('refresh rotates, reuse revokes the entire family and another login stays valid', async (t) => {
  const { client, advance } = await fixture(t)
  const first = client(),
    second = client()
  await first.register()
  await second.post('login', first.passkey.login(await second.post('login/options')))
  const previous = first.cookies.get('__Host-mc-refresh')
  assert.ok(previous)
  advance(accessLife + 1)
  await first.post('profile', {}, 401)
  await first.post('refresh')
  await first.post('profile')
  assert.notEqual(first.cookies.get('__Host-mc-refresh'), previous)
  const replay = client()
  replay.cookies.set('__Host-mc-refresh', previous)
  await replay.post('refresh', {}, 401)
  await first.post('profile', {}, 401)
  await first.post('refresh', {}, 401)
  await second.post('refresh')
  await second.post('profile')
  advance(31 * day)
  await second.post('refresh', {}, 401)
})

test('a linked computer and a proven device get a short signed certificate. Revoke and erase cascade', async (t) => {
  const { client, db, signing } = await fixture(t)
  const browser = client(),
    other = client(),
    bearer = random(),
    host = client(bearer)
  await browser.register()
  await other.register()
  const exchange = z.object({ nonce: z.string(), key: z.string() }).parse(await host.post('host/challenge'))
  const { code, attempt } = z
    .object({ code: z.string(), attempt: z.string() })
    .parse(await host.post('host/begin', answer(origin, machine, machineKey, digest(bearer), exchange)))
  await client(random()).post('host/poll', { attempt }, 404)
  assert.deepEqual(await host.post('host/poll', { attempt }), { pending: true })
  const { fingerprint } = z.object({ fingerprint: z.string() }).parse(await browser.post('link/inspect', { code }))
  await browser.post('link/confirm', { code, fingerprint: random() }, 409)
  await browser.post('link/confirm', { code, fingerprint })
  await other.post('link/inspect', { code }, 404)
  await host.post('host/poll', { attempt })
  await host.post('host/poll', { attempt }, 404)
  const profile = z.object({ computers: z.array(z.unknown()), challenge: z.string() })
  assert.deepEqual(profile.parse(await other.post('profile')).computers, [])
  const { challenge, computers } = profile.parse(await browser.post('profile'))
  assert.equal(computers.length, 1)
  const pair = signingPair()
  const device = {
    key: pair.point.toString('base64url'),
    name: 'Browser',
    signature: sign('sha256', Buffer.from(challenge), { key: pair.privateKey, dsaEncoding: 'ieee-p1363' }).toString(
      'base64url',
    ),
  }
  await other.post('device/register', device, 403)
  const { id } = z.object({ id: z.string() }).parse(await browser.post('device/register', device))
  assert.equal(id, digest(pair.point))
  const target = { serverId: machine.serverId }
  await other.post('certificate', target, 404)
  const { certificate } = z.object({ certificate: z.string() }).parse(await browser.post('certificate', target))
  const [payload, sig] = certificate.split('.')
  assert.ok(payload && sig)
  assert.ok(
    verify(
      'sha256',
      Buffer.from('mighty-web-cert-v1.' + payload),
      { key: signing.publicKey, dsaEncoding: 'ieee-p1363' },
      Buffer.from(sig, 'base64url'),
    ),
  )
  const claims = JSON.parse(Buffer.from(payload, 'base64url').toString())
  assert.equal(claims.exp - claims.iat, certificateLife)
  assert.equal(claims.serverId, machine.serverId)
  assert.equal(claims.device, id)
  const second = client()
  await second.post('login', browser.passkey.login(await second.post('login/options')))
  await second.post('device/revoke', { id })
  await browser.post('profile', {}, 401)
  const sync = z
    .object({ sessions: z.array(z.string()), devices: z.array(z.string()) })
    .parse(await host.post('host/sync', target))
  assert.ok(sync.devices.includes(id))
  assert.ok(sync.sessions.includes(claims.session))
  await second.post('delete', { confirm: true })
  await host.post('host/sync', target, 401)
  for (const table of ['sessions', 'hosts', 'devices', 'linking', 'audit']) {
    assert.equal(db.all('SELECT * FROM ' + table + ' WHERE account=?', claims.account).length, 0)
  }
  assert.equal(db.all('SELECT * FROM accounts WHERE id=?', claims.account).length, 0)
  await other.post('profile')
})
test('deny cross-site requests, work payloads and excess login attempts. No body or IP in audit', async (t) => {
  const { client, db, url } = await fixture(t)
  const user = client()
  assert.equal((await fetch(url + '/healthz')).status, 200)
  await user.post('register/options', {}, 403, { Origin: 'https://another.example.test' })
  await user.post('login/options', {}, 403, { 'X-Mighty-Web': '' })
  await user.post('login/options', {}, 403, { 'Sec-Fetch-Site': 'cross-site' })
  await user.register()
  await user.post('profile', { text: 'private task' }, 400)
  await user.post('certificate', { serverId: machine.serverId, file: 'notes' }, 400)
  for (let i = 0; i < 18; i++) await user.post('login/options')
  await user.post('login/options', {}, 429)
  const audit = JSON.stringify(db.all('SELECT * FROM audit'))
  assert.doesNotMatch(audit, /private task|notes|127\.0\.0\.1|Cookie|publicKey/)
})
