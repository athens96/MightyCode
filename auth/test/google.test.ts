import { test, type TestContext } from 'node:test'
import assert from 'node:assert/strict'
import { once } from 'node:events'
import { createHash } from 'node:crypto'
import { mkdtempSync, rmSync, utimesSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { z } from 'zod'
import { accountServer } from '../src/server.ts'
import { readGoogleClient } from '../src/google.ts'
import { Store } from '../src/store.ts'
import { authenticator, signingPair } from './passkey.ts'

const origin = 'https://desk.example.test'
const client = { id: 'client-1.apps.googleusercontent.com', secret: 'test-secret' }
const adminEmail = 'owner@example.test'
type Claims = Record<string, unknown>

async function fixture(t: TestContext, options: { passkeySignup?: boolean } = {}) {
  let seconds = 1_800_000_000
  const db = new Store(':memory:', () => seconds)
  const backups = mkdtempSync(join(tmpdir(), 'mc-backups-'))
  writeFileSync(join(backups, 'a.sqlite'), '')
  utimesSync(join(backups, 'a.sqlite'), seconds - 60, seconds - 60)
  const releaseFile = join(backups, '..', 'release-' + Date.now())
  writeFileSync(releaseFile, 'abc123def456\n')
  // Google's token endpoint: hands back an ID token for the next person, with the nonce the flow sent.
  const exchanges: URLSearchParams[] = []
  let next: { claims: Claims; nonce?: string } = { claims: {} }
  const api = accountServer({
    store: db,
    origin,
    key: signingPair().privateKey,
    google: client,
    admins: [adminEmail.toUpperCase()],
    service: { started: seconds - 100, releaseFile, backups },
    passkeySignup: options.passkeySignup ?? false,
    exchange: async (form) => {
      exchanges.push(form)
      const payload = Buffer.from(JSON.stringify(next.claims)).toString('base64url')
      return { id_token: 'e30.' + payload + '.sig', access_token: 'unused' }
    },
  })
  api.listen(0, '127.0.0.1')
  await once(api, 'listening')
  t.after(() => {
    api.closeAllConnections()
    api.close()
    db.db.close()
    rmSync(backups, { recursive: true, force: true })
    rmSync(releaseFile, { force: true })
  })
  const addr = api.address()
  assert.ok(addr && typeof addr === 'object')
  const url = 'http://127.0.0.1:' + addr.port
  function browser() {
    const cookies = new Map<string, string>()
    const jar = () => [...cookies].map(([k, v]) => k + '=' + v).join('; ')
    const keep = (res: Response) => {
      for (const value of res.headers.getSetCookie()) {
        assert.match(value, /^__Host-mc-\w+=[^;]*; Path=\/; HttpOnly; Secure; SameSite=(Strict|Lax); Max-Age=\d+$/)
        const [key, content = ''] = value.split(';')[0]?.split('=') ?? []
        if (key) {
          if (content) cookies.set(key, content)
          else cookies.delete(key)
        }
      }
    }
    async function post(path: string, body: unknown = {}, status = 200) {
      const res = await fetch(url + '/api/' + path, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Origin: origin, 'X-Mighty-Web': '1', Cookie: jar() },
        body: JSON.stringify(body),
      })
      const result: unknown = await res.json()
      assert.equal(res.status, status, path + ' ' + JSON.stringify(result))
      keep(res)
      return result
    }
    async function start() {
      const { url: to } = z.object({ url: z.string() }).parse(await post('google/start'))
      return new URL(to)
    }
    async function callback(query: string, withCookies = true) {
      const res = await fetch(url + '/api/google/callback?' + query, {
        redirect: 'manual',
        headers: withCookies ? { Cookie: jar() } : {},
      })
      assert.equal(res.status, 303)
      keep(res)
      return z.string().parse(res.headers.get('location'))
    }
    /** The whole Google round trip for one person. */
    async function google(email: string, extra: Claims = {}, sub = 'sub-' + email.replace(/[^0-9A-Za-z_-]/g, '_')) {
      const to = await start()
      const nonce = to.searchParams.get('nonce') ?? ''
      next = {
        claims: {
          iss: 'https://accounts.google.com',
          aud: client.id,
          azp: client.id,
          sub,
          email,
          email_verified: true,
          name: 'Person\u0000 ' + email.split('@')[0],
          nonce,
          iat: seconds,
          exp: seconds + 3600,
          ...extra,
        },
      }
      return callback(new URLSearchParams({ state: to.searchParams.get('state') ?? '', code: 'code-1' }).toString())
    }
    /** Finishes a flow already started, with Google's answer for `email`. */
    function callbackWith(query: string, nonce: string, email: string) {
      next = {
        claims: {
          iss: 'https://accounts.google.com',
          aud: client.id,
          sub: 'sub-' + email.replace(/[^0-9A-Za-z_-]/g, '_'),
          email,
          email_verified: true,
          nonce,
          iat: seconds,
          exp: seconds + 3600,
        },
      }
      return callback(query)
    }
    return { post, start, callback, callbackWith, google, cookies }
  }
  return { db, browser, exchanges, tick: (s: number) => (seconds += s) }
}
const profile = z.object({
  account: z.string(),
  email: z.string().nullable(),
  name: z.string().nullable(),
  status: z.enum(['active', 'pending', 'blocked']),
  admin: z.boolean(),
  google: z.boolean(),
})

test('the start URL uses PKCE, state and nonce, and the code is traded with the verifier', async (t) => {
  const { browser, exchanges } = await fixture(t)
  const owner = browser()
  const to = await owner.start()
  assert.equal(to.origin + to.pathname, 'https://accounts.google.com/o/oauth2/v2/auth')
  assert.equal(to.searchParams.get('client_id'), client.id)
  assert.equal(to.searchParams.get('redirect_uri'), origin + '/api/google/callback')
  assert.equal(to.searchParams.get('code_challenge_method'), 'S256')
  assert.equal(to.searchParams.get('scope'), 'openid email profile')
  assert.ok(owner.cookies.get('__Host-mc-google'))
  assert.equal(await owner.google(adminEmail), '/#signin=ok')
  const form = exchanges.at(-1)
  assert.ok(form)
  assert.equal(form.get('client_secret'), client.secret)
  assert.equal(form.get('grant_type'), 'authorization_code')
  assert.equal(form.get('redirect_uri'), origin + '/api/google/callback')
  // The flow cookie is gone after the round trip and the session cookies are set.
  assert.equal(owner.cookies.has('__Host-mc-google'), false)
  assert.ok(owner.cookies.get('__Host-mc-access'))
  const me = profile.parse(await owner.post('profile'))
  assert.deepEqual([me.email, me.status, me.admin, me.google], [adminEmail, 'active', true, true])
  assert.equal(me.name, 'Person owner', 'control characters are dropped from the name')
  const verifier = form.get('code_verifier') ?? ''
  const challenge = createHash('sha256').update(verifier).digest('base64url')
  const second = await owner.start()
  assert.notEqual(second.searchParams.get('code_challenge'), challenge, 'each flow has its own verifier')
})

test('a forged, replayed or mismatched answer from Google signs nobody in', async (t) => {
  const { browser, db } = await fixture(t)
  const person = browser()
  // Another browser's flow: the cookie binds the flow to the browser that began it.
  const victim = browser()
  const to = await person.start()
  const state = to.searchParams.get('state') ?? ''
  assert.equal(await victim.callback(new URLSearchParams({ state, code: 'c' }).toString()), '/#signin=failed')
  assert.equal(await person.callback(new URLSearchParams({ state, code: 'c' }).toString()), '/#signin=failed')
  for (const bad of [
    { email_verified: false },
    { aud: 'someone-else' },
    { azp: 'someone-else' },
    { iss: 'https://evil.example' },
    { nonce: 'wrong' },
    { exp: 1 },
  ])
    assert.equal(await person.google('a@example.test', bad), '/#signin=failed', JSON.stringify(bad))
  assert.equal(await person.callback('error=access_denied&state=x'), '/#signin=cancelled')
  assert.equal(person.cookies.has('__Host-mc-access'), false)
  assert.equal(db.one('SELECT count(*) AS n FROM accounts')?.n, 0)
})

test('sign-up waits for approval, can be opened or closed, and the admin manages accounts', async (t) => {
  const { browser, db } = await fixture(t)
  const owner = browser()
  await owner.google(adminEmail)
  const guest = browser()
  assert.equal(await guest.google('guest@example.test'), '/#signin=pending')
  const waiting = profile.parse(await guest.post('profile'))
  assert.deepEqual([waiting.status, waiting.admin], ['pending', false])
  // A pending account may not use the service, nor the admin routes.
  await guest.post('certificate', { serverId: 'a'.repeat(64) }, 403)
  await guest.post('admin/accounts', {}, 403)

  const list = z
    .object({ accounts: z.array(z.object({ id: z.string(), email: z.string().nullable(), status: z.string(), admin: z.boolean() })) })
    .parse(await owner.post('admin/accounts'))
  assert.equal(list.accounts[0]?.email, 'guest@example.test', 'pending accounts come first')
  const guestId = list.accounts[0]?.id ?? ''
  const ownerId = list.accounts.find((a) => a.admin)?.id ?? ''
  await owner.post('admin/account', { id: ownerId, action: 'block' }, 409)
  await owner.post('admin/account', { id: 'x'.repeat(43), action: 'approve' }, 404)
  await owner.post('admin/account', { id: guestId, action: 'approve' })
  assert.equal(profile.parse(await guest.post('profile')).status, 'active')

  // Blocking ends the sessions at once and keeps the person out.
  await owner.post('admin/account', { id: guestId, action: 'block' })
  await guest.post('profile', {}, 401)
  assert.equal(await guest.google('guest@example.test'), '/#signin=blocked')
  await owner.post('admin/account', { id: guestId, action: 'unblock' })
  assert.equal(await guest.google('guest@example.test'), '/#signin=ok')
  await owner.post('admin/account', { id: guestId, action: 'signout' })
  await guest.post('profile', {}, 401)

  await owner.post('admin/signup', { mode: 'closed' })
  const stranger = browser()
  assert.equal(await stranger.google('stranger@example.test'), '/#signin=closed')
  await owner.post('admin/signup', { mode: 'open' })
  assert.equal(await stranger.google('stranger@example.test'), '/#signin=ok')
  await owner.post('admin/signup', { mode: 'sometimes' }, 400)

  await owner.post('admin/account', { id: guestId, action: 'delete' }, 400)
  await owner.post('admin/account', { id: guestId, action: 'delete', confirm: true })
  assert.equal(db.one('SELECT count(*) AS n FROM accounts WHERE id=?', guestId)?.n, 0)

  const overview = z
    .object({
      release: z.string().nullable(),
      signup: z.string(),
      accounts: z.object({ total: z.number(), active: z.number(), pending: z.number(), blocked: z.number() }),
      backup: z.object({ last: z.number().nullable(), count: z.number() }),
      events: z.object({ signIn: z.number(), denied: z.number(), rateLimit: z.number() }),
      dbBytes: z.number(),
      started: z.number(),
      now: z.number(),
    })
    .parse(await owner.post('admin/overview'))
  assert.equal(overview.release, 'abc123def456')
  assert.equal(overview.signup, 'open')
  assert.deepEqual(overview.accounts, { total: 2, active: 2, pending: 0, blocked: 0 })
  assert.equal(overview.backup.count, 1)
  assert.equal(overview.backup.last, overview.now - 60)
  // The deleted guest's audit rows went with its account; the owner and the stranger signed in.
  assert.ok(overview.events.signIn >= 2)
  assert.ok(overview.dbBytes > 0)
  assert.equal(overview.now - overview.started, 100)
})

test('an account made with a passkey keeps everything when it links Google, then signs in with Google only', async (t) => {
  const { browser } = await fixture(t, { passkeySignup: true })
  const old = browser()
  const passkey = authenticator(origin)
  await old.post('register', passkey.register(await old.post('register/options')))
  const before = profile.parse(await old.post('profile'))
  assert.deepEqual([before.status, before.google, before.email], ['active', false, null])
  // Another person's Google account cannot be taken over by linking.
  const other = browser()
  await other.google('other@example.test')
  assert.equal(await old.google('other@example.test'), '/#signin=taken')
  assert.equal(await old.google('old@example.test'), '/#signin=ok')
  const after = profile.parse(await old.post('profile'))
  assert.equal(after.account, before.account)
  assert.deepEqual([after.google, after.email, after.status], [true, 'old@example.test', 'active'])
  const fresh = browser()
  await fresh.post('login', passkey.login(await fresh.post('login/options')), 403)
  assert.equal(await fresh.google('old@example.test'), '/#signin=ok')
  assert.equal(profile.parse(await fresh.post('profile')).account, before.account)
})

test('the service makes no passkey accounts, and Google sign-in needs its client', async (t) => {
  const { browser } = await fixture(t)
  const user = browser()
  await user.post('register/options', {}, 404)
  await user.post('recover/options', { code: 'a'.repeat(32) }, 404)
  await user.post('register', {}, 404)
  await user.post('login/options')
  assert.deepEqual(readGoogleClient('{"web":{"client_id":"a","client_secret":"b","redirect_uris":[]}}'), {
    id: 'a',
    secret: 'b',
  })
  assert.deepEqual(readGoogleClient('{"client_id":"a","client_secret":"b"}'), { id: 'a', secret: 'b' })
  assert.throws(() => readGoogleClient('{"installed":{}}'))
  const db = new Store(':memory:')
  const plain = accountServer({ store: db, origin, key: signingPair().privateKey })
  plain.listen(0, '127.0.0.1')
  await once(plain, 'listening')
  t.after(() => {
    plain.closeAllConnections()
    plain.close()
    db.db.close()
  })
  const addr = plain.address()
  assert.ok(addr && typeof addr === 'object')
  const res = await fetch(`http://127.0.0.1:${addr.port}/api/google/start`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Origin: origin, 'X-Mighty-Web': '1' },
    body: '{}',
  })
  assert.equal(res.status, 503)
})

test("another browser that holds the state cannot end this browser's sign-in", async (t) => {
  const { browser } = await fixture(t)
  const owner = browser()
  const stranger = browser()
  const to = await owner.start()
  const state = to.searchParams.get('state') ?? ''
  const query = new URLSearchParams({ state, code: 'code-1' }).toString()
  // Without the flow cookie, the callback fails and leaves the flow alone.
  assert.equal(await stranger.callback(query, false), '/#signin=failed')
  // The browser that began it still finishes it (same state, its own cookie).
  const nonce = to.searchParams.get('nonce') ?? ''
  assert.equal(await owner.callbackWith(query, nonce, adminEmail), '/#signin=ok')
})
