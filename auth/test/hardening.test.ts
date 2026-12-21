// MC-512: the account server's fixes for the MC-511 review (S1, S2, S4, S5, S6, S7, P4), each from its repro.
import { test, type TestContext } from 'node:test'
import assert from 'node:assert/strict'
import { once } from 'node:events'
import { z } from 'zod'
import { accountServer } from '../src/server.ts'
import { day, minute, Store } from '../src/store.ts'
import { authenticator, signingPair } from './passkey.ts'

const origin = 'https://desk.example.test'
const client = { id: 'client-1.apps.googleusercontent.com', secret: 'test-secret' }
const adminEmail = 'admin@example.com'
const profile = z.object({ account: z.string(), admin: z.boolean(), status: z.string(), google: z.boolean() })

async function fixture(t: TestContext, { db }: { db?: Store } = {}) {
  let seconds = 1_800_000_000
  const store = db ?? new Store(':memory:', () => seconds)
  let next: Record<string, unknown> = {}
  async function serve() {
    const api = accountServer({
      store,
      origin,
      key: signingPair().privateKey,
      google: client,
      admins: [adminEmail],
      trustProxy: true,
      passkeySignup: true,
      exchange: async () => ({ id_token: 'e30.' + Buffer.from(JSON.stringify(next)).toString('base64url') + '.sig' }),
    })
    api.listen(0, '127.0.0.1')
    await once(api, 'listening')
    const addr = api.address()
    assert.ok(addr && typeof addr === 'object')
    return { api, url: 'http://127.0.0.1:' + addr.port }
  }
  let { api, url } = await serve()
  t.after(() => {
    api.closeAllConnections()
    api.close()
    store.db.close()
  })
  /** Stops the server and starts another on the same database, as a restart or deploy does. */
  async function restart() {
    api.closeAllConnections()
    api.close()
    ;({ api, url } = await serve())
  }
  function browser(ip = '192.0.2.1') {
    const cookies = new Map<string, string>()
    const jar = (only?: string[]) =>
      [...cookies]
        .filter(([k]) => !only || only.includes(k))
        .map(([k, v]) => k + '=' + v)
        .join('; ')
    const keep = (res: Response) => {
      for (const value of res.headers.getSetCookie()) {
        const [key, content = ''] = value.split(';')[0]?.split('=') ?? []
        if (!key) continue
        if (content) cookies.set(key, content)
        else cookies.delete(key)
      }
    }
    async function raw(path: string, body: unknown = {}) {
      const res = await fetch(url + '/api/' + path, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Origin: origin,
          'X-Mighty-Web': '1',
          'X-Real-IP': ip,
          Cookie: jar(),
        },
        body: JSON.stringify(body),
      })
      const result: unknown = await res.json()
      keep(res)
      return { status: res.status, result }
    }
    async function post(path: string, body: unknown = {}, status = 200) {
      const r = await raw(path, body)
      assert.equal(r.status, status, path + ' ' + JSON.stringify(r.result))
      return r.result
    }
    async function start() {
      return new URL(z.object({ url: z.string() }).parse(await post('google/start')).url)
    }
    // Google's redirect back is cross-site: the browser sends only the Lax flow cookie, not the Strict session cookies.
    async function back(to: URL, email: string, sub: string, cookie = jar(['__Host-mc-google'])) {
      next = {
        iss: 'https://accounts.google.com',
        aud: client.id,
        sub,
        email,
        email_verified: true,
        nonce: to.searchParams.get('nonce'),
        iat: seconds,
        exp: seconds + 3600,
      }
      const query = new URLSearchParams({ state: to.searchParams.get('state') ?? '', code: 'c' })
      const res = await fetch(url + '/api/google/callback?' + query, {
        redirect: 'manual',
        headers: { Cookie: cookie, 'X-Real-IP': ip },
      })
      keep(res)
      return res.headers.get('location')
    }
    async function google(email: string, sub = 'sub-' + email.replace(/[^0-9A-Za-z_-]/g, '_')) {
      return back(await start(), email, sub)
    }
    return { post, raw, start, back, google, cookies, jar }
  }
  return { db: store, browser, restart, tick: (s: number) => (seconds += s) }
}

test('S1: no number of addresses can fill a table of Google sign-ins and refuse other people', async (t) => {
  const { browser, tick } = await fixture(t)
  // 2048 starts from 256 /64s inside one /56 filled the old table for 10 minutes.
  for (let i = 0; i < 256; i++) {
    const attacker = browser(`2001:db8:0:${i.toString(16)}::1`)
    for (let n = 0; n < 8; n++) await attacker.post('google/start')
  }
  const victim = browser('198.51.100.20')
  assert.equal(await victim.google('victim@example.com'), '/#signin=pending')
  tick(9 * minute)
  assert.equal((await browser('198.51.100.21').raw('google/start')).status, 200)
})

test('S1: the sealed flow finishes once, in the browser that began it, before it expires and before a restart', async (t) => {
  const { browser, tick, restart } = await fixture(t)
  const person = browser()
  const cookieLength = async () => {
    await person.start()
    return person.cookies.get('__Host-mc-google')?.length ?? 0
  }
  assert.ok((await cookieLength()) < 1024, 'the sealed flow stays a small cookie')

  // Replay: the same state and cookie a second time.
  const to = await person.start()
  const sealed = person.jar(['__Host-mc-google'])
  assert.equal(await person.back(to, adminEmail, 'sub-admin', sealed), '/#signin=ok')
  assert.equal(await person.back(to, adminEmail, 'sub-admin', sealed), '/#signin=failed')

  // Another flow's cookie, a changed cookie or no cookie does not finish this state.
  const first = await person.start()
  const firstCookie = person.jar(['__Host-mc-google'])
  const second = await person.start()
  assert.equal(await person.back(second, adminEmail, 'sub-admin', firstCookie), '/#signin=failed')
  const value = firstCookie.split('=')[1] ?? ''
  const flipped = value.slice(0, 20) + (value[20] === 'A' ? 'B' : 'A') + value.slice(21)
  assert.equal(await person.back(first, adminEmail, 'sub-admin', '__Host-mc-google=' + flipped), '/#signin=failed')
  assert.equal(await person.back(first, adminEmail, 'sub-admin', ''), '/#signin=failed')
  // Those failures leave the flow alone for the browser that holds it.
  assert.equal(await person.back(first, adminEmail, 'sub-admin', firstCookie), '/#signin=ok')

  // After 10 minutes, or after a restart, a flow in progress no longer finishes.
  const late = await person.start()
  tick(10 * minute + 1)
  assert.equal(await person.back(late, adminEmail, 'sub-admin'), '/#signin=failed')
  const restarted = await person.start()
  await restart()
  assert.equal(await person.back(restarted, adminEmail, 'sub-admin'), '/#signin=failed')
  assert.equal(await person.google(adminEmail, 'sub-admin'), '/#signin=ok')
})

test('S2: refused requests are counted, not written one row each', async (t) => {
  const { db, browser, tick } = await fixture(t)
  const admin = browser('192.0.2.50')
  assert.equal(await admin.google(adminEmail), '/#signin=ok')
  const one = browser('203.0.113.9')
  const statuses = new Map<number, number>()
  for (let i = 0; i < 1000; i++) {
    const { status } = await one.raw('login/options')
    statuses.set(status, (statuses.get(status) ?? 0) + 1)
  }
  for (let i = 0; i < 50; i++) assert.equal((await browser('203.0.113.10').raw('profile')).status, 401)
  assert.equal(statuses.get(429), 980)
  const count = (table: string) => Number(db.one(`SELECT count(*) AS n FROM ${table}`)?.n)
  const rows = () => count('audit') + count('refusals')
  assert.ok(rows() < 10, 'at most a few rows, not one per refusal: ' + rows())
  const overview = z
    .object({ events: z.object({ denied: z.number(), rateLimit: z.number() }) })
    .parse(await admin.post('admin/overview'))
  assert.deepEqual(overview.events, { denied: 50, rateLimit: 980 })
  // Counted refusals reach the database within a minute, with the next request.
  tick(minute + 1)
  await admin.post('profile')
  assert.equal(db.one("SELECT sum(n) AS n FROM refusals WHERE event='rate-limit'")?.n, 980)
  assert.equal(db.one("SELECT sum(n) AS n FROM refusals WHERE event='denied'")?.n, 50)
})

test('S4: linking Google to a passkey account needs a passkey sign-in just before, and that session still signed in', async (t) => {
  const { browser, tick } = await fixture(t)
  const owner = browser()
  const passkey = authenticator(origin)
  await owner.post('register', passkey.register(await owner.post('register/options')))
  const account = profile.parse(await owner.post('profile')).account
  // 20 days of refreshes later, a copy of the cookies is not enough to link another Google account.
  for (let d = 0; d < 20; d++) {
    tick(day)
    await owner.post('refresh')
  }
  const thief = browser('203.0.113.66')
  for (const [k, v] of owner.cookies) thief.cookies.set(k, v)
  await thief.post('google/start', {}, 403)
  assert.equal(profile.parse(await thief.post('profile')).google, false)
  const back = browser()
  await back.post('login', passkey.login(await back.post('login/options'), 1))

  // Signed out between the start and Google's answer: nothing is linked.
  const to = await back.start()
  const sealed = back.jar(['__Host-mc-google'])
  await back.post('logout')
  assert.equal(await back.back(to, 'owner@example.com', 'sub-owner', sealed), '/#signin=failed')
  await back.post('login', passkey.login(await back.post('login/options'), 2))
  assert.equal(profile.parse(await back.post('profile')).google, false)

  // Five minutes after a passkey sign-in the link still starts; after that it asks for a new sign-in.
  tick(5 * minute)
  assert.equal(await back.google('owner@example.com', 'sub-owner'), '/#signin=ok')
  const linked = profile.parse(await back.post('profile'))
  assert.deepEqual([linked.account, linked.google], [account, true])
  const other = browser()
  await other.post('register', authenticator(origin).register(await other.post('register/options')))
  tick(5 * minute + 1)
  await other.post('google/start', {}, 403)
})

test('S5: admin rights stay with the Google account that first signed in with the listed email', async (t) => {
  const { browser } = await fixture(t)
  const first = browser(),
    second = browser('192.0.2.2')
  assert.equal(await first.google(adminEmail, 'sub-original'), '/#signin=ok')
  // A different Google account with the same verified email is an ordinary new account.
  assert.equal(await second.google(adminEmail, 'sub-recycled'), '/#signin=pending')
  const p1 = profile.parse(await first.post('profile'))
  const p2 = profile.parse(await second.post('profile'))
  assert.deepEqual([p1.admin, p2.admin], [true, false])
  await second.post('admin/accounts', {}, 403)
  await first.post('admin/account', { id: p2.account, action: 'block' })
  const list = z
    .object({ accounts: z.array(z.object({ id: z.string(), admin: z.boolean() })) })
    .parse(await first.post('admin/accounts'))
  assert.deepEqual(list.accounts.filter((a) => a.admin).map((a) => a.id), [p1.account])
})

test('S5: an admin who signed in before the binding keeps admin; another Google account with the email does not', async (t) => {
  const db = new Store(':memory:', () => 1_800_000_000)
  // As MC-509 left it: one Google account signed in with the admin email, and no binding.
  db.run("INSERT INTO accounts VALUES('a'||hex(randomblob(21)),'r1','google:1','',0)")
  const account = String(db.one('SELECT id FROM accounts')?.id)
  db.run("INSERT INTO members(account,sub,email,status) VALUES(?,'sub-before',?,'active')", account, adminEmail)
  const { browser } = await fixture(t, { db })
  assert.equal(db.one('SELECT sub FROM admins WHERE email=?', adminEmail)?.sub, 'sub-before')
  const owner = browser()
  assert.equal(await owner.google(adminEmail, 'sub-before'), '/#signin=ok')
  assert.equal(profile.parse(await owner.post('profile')).admin, true)
  const other = browser('192.0.2.3')
  assert.equal(await other.google(adminEmail, 'sub-other'), '/#signin=pending')
  assert.equal(profile.parse(await other.post('profile')).admin, false)
})

test('S6: a session that keeps refreshing still ends 90 days after its sign-in', async (t) => {
  const { browser, tick } = await fixture(t)
  const user = browser()
  await user.google('long@example.com')
  for (let d = 0; d < 87; d += 29) {
    tick(29 * day)
    await user.post('refresh')
  }
  tick(2 * day)
  await user.post('refresh')
  await user.post('profile')
  tick(day)
  await user.post('refresh', {}, 401)
  await user.post('profile', {}, 401)
  // Signing in again starts a new 90 days.
  assert.equal(await user.google('long@example.com'), '/#signin=pending')
  await user.post('profile')
})

test('S7: signing in with Google again ends the session it replaces', async (t) => {
  const { browser, db } = await fixture(t)
  const user = browser()
  await user.google(adminEmail)
  const oldAccess = user.cookies.get('__Host-mc-access') ?? ''
  const oldRefresh = user.cookies.get('__Host-mc-refresh') ?? ''
  await user.google(adminEmail)
  assert.throws(() => db.authenticate(oldAccess))
  assert.throws(() => db.rotate(oldRefresh))
  await user.post('profile')
  // Only the refresh cookie left (the access token expired): that session is replaced too.
  user.cookies.delete('__Host-mc-access')
  const refresh = user.cookies.get('__Host-mc-refresh') ?? ''
  await user.google(adminEmail)
  assert.equal(db.familyOf(refresh), null)
  assert.equal(db.one('SELECT count(*) AS n FROM sessions WHERE revoked IS NULL')?.n, 1)
})

test('P4: deleting a session finds its spent refresh tokens through an index, and the schema only grows', () => {
  const db = new Store(':memory:')
  const plan = db
    .all('EXPLAIN QUERY PLAN DELETE FROM consumed WHERE family=?', 'x')
    .map((row) => String(row.detail))
    .join('\n')
  assert.match(plan, /USING (COVERING )?INDEX consumed_family/)
  for (const [table, index] of [
    ['audit', 'audit_account'],
    ['linking', 'linking_account'],
  ] as const) {
    const detail = db
      .all(`EXPLAIN QUERY PLAN SELECT 1 FROM ${table} WHERE account=?`, 'x')
      .map((row) => String(row.detail))
      .join('\n')
    assert.match(detail, new RegExp('INDEX ' + index))
  }
  // The build before MC-512 inserts by position into these tables, so a rollback keeps working.
  const columns = (table: string) => db.all(`PRAGMA table_info(${table})`).length
  assert.deepEqual(
    ['accounts', 'sessions', 'consumed', 'audit', 'members', 'linking'].map(columns),
    [5, 9, 2, 3, 7, 11],
  )
  db.db.close()
})
