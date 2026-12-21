import { createServer, type IncomingMessage, type ServerResponse } from 'node:http'
import type { KeyObject } from 'node:crypto'
import { isIPv4, isIPv6 } from 'node:net'
import { z } from 'zod'
import { Admin, type Service } from './admin.ts'
import { Devices, linkCode } from './devices.ts'
import { flowLife, Google, type Exchange, type GoogleClient, type Identity } from './google.ts'
import { Passkeys } from './passkeys.ts'
import { accessLife, digest, id, minute, random, refreshLife, Refusal, serverId, Store } from './store.ts'

function cookie(name: string, value: string, seconds: number, site: 'Strict' | 'Lax' = 'Strict') {
  return `__Host-mc-${name}=${value}; Path=/; HttpOnly; Secure; SameSite=${site}; Max-Age=${seconds}`
}
function tokens(res: ServerResponse, pair?: { access: string; refresh: string }) {
  res.setHeader('Set-Cookie', [
    cookie('access', pair?.access ?? '', pair ? accessLife : 0),
    cookie('refresh', pair?.refresh ?? '', pair ? refreshLife : 0),
    cookie('flow', '', 0),
  ])
}
function readCookie(req: IncomingMessage, name: string) {
  const prefix = '__Host-mc-' + name + '='
  return (
    req.headers.cookie
      ?.split(';')
      .map((s) => s.trim())
      .find((c) => c.startsWith(prefix))
      ?.slice(prefix.length) ?? ''
  )
}
async function readBody(req: IncomingMessage): Promise<unknown> {
  if (req.headers['content-type']?.split(';')[0]?.trim() !== 'application/json') throw new Refusal(415)
  const buffers: Buffer[] = []
  let size = 0
  for await (const chunk of req) {
    const bytes = Buffer.from(chunk)
    size += bytes.length
    if (size > 32768) throw new Refusal(413)
    buffers.push(bytes)
  }
  try {
    return JSON.parse(Buffer.concat(buffers).toString('utf8'))
  } catch {
    throw new Refusal(400)
  }
}

// Windows are kept in the order they started. A full table drops the oldest window rather than refusing every
// new key, so many real addresses at once cannot block sign-in or host sync for everyone else (MC-500).
export class Attempts {
  private entries = new Map<string, { count: number; end: number }>()
  private readonly capacity: number
  constructor(capacity = 4096) {
    this.capacity = capacity
  }
  take(key: string, limit: number, now: number) {
    const bucket = this.entries.get(key)
    if (bucket && bucket.end > now) {
      if (++bucket.count > limit) throw new Refusal(429)
      return
    }
    this.entries.delete(key)
    if (this.entries.size >= this.capacity) {
      for (const [k, b] of this.entries) if (b.end <= now) this.entries.delete(k)
      for (const k of this.entries.keys()) {
        if (this.entries.size < this.capacity) break
        this.entries.delete(k)
      }
    }
    this.entries.set(key, { count: 1, end: now + minute })
  }
}
/**
 * The client a rate limit counts. One IPv6 client usually holds a whole /64, so it counts by its
 * /64 prefix; an IPv4 address (also when IPv4-mapped) counts by itself. Anything else is kept as it is.
 */
export function clientKey(address: string) {
  const bare = address.split('%')[0] ?? ''
  if (isIPv4(bare)) return bare
  if (!isIPv6(bare)) return address
  let text = bare.toLowerCase()
  const dotted = /(\d+)\.(\d+)\.(\d+)\.(\d+)$/.exec(text)
  if (dotted) {
    const [a, b, c, d] = dotted.slice(1).map(Number) as [number, number, number, number]
    text = text.slice(0, dotted.index) + ((a << 8) | b).toString(16) + ':' + ((c << 8) | d).toString(16)
  }
  const [head = '', tail] = text.split('::')
  const front = head ? head.split(':') : []
  const back = tail ? tail.split(':') : []
  const groups =
    tail === undefined ? front : [...front, ...Array<string>(8 - front.length - back.length).fill('0'), ...back]
  const words = groups.map((group) => parseInt(group, 16))
  const word = (i: number) => words[i] ?? 0
  if (words.slice(0, 5).every((w) => w === 0) && word(5) === 0xffff)
    return [word(6) >> 8, word(6) & 255, word(7) >> 8, word(7) & 255].join('.')
  return words
    .slice(0, 4)
    .map((w) => w.toString(16))
    .join(':') + '::/64'
}

const flag = z.enum(['0', '1']).optional()
const given = (value: string | undefined) => (value === '' ? undefined : value)
const loopback = new Set(['127.0.0.1', '::1', 'localhost'])
/**
 * Where the server listens and whether it trusts the proxy's `X-Real-IP` as the client address:
 * - `MC_TRUST_PROXY=1`: a reverse proxy on the same machine (nginx) sets `X-Real-IP`.
 *   The listen address does not change.
 * - `HOST`: the listen address, `127.0.0.1` unless set. `PORT`: the port, 8080 unless set.
 * - `MC_BEHIND_CADDY=1`: the Docker deployment behind Caddy. Trusts `X-Real-IP` and listens on `0.0.0.0`
 *   unless `HOST` is set.
 * Without either flag `X-Real-IP` is ignored and the socket address is the client address.
 */
export function listening(env: Record<string, string | undefined>) {
  const caddy = flag.parse(given(env.MC_BEHIND_CADDY)) === '1'
  const trustProxy = caddy || flag.parse(given(env.MC_TRUST_PROXY)) === '1'
  const text = env.PORT ?? '8080'
  const port = Number(text)
  if (!/^[0-9]{1,5}$/.test(text) || port < 1 || port > 65535) throw new Error('PORT must be a number from 1 to 65535')
  const host = given(env.HOST) ?? (caddy ? '0.0.0.0' : '127.0.0.1')
  // Anyone who can reach a socket that trusts X-Real-IP could pick their own address.
  if (trustProxy && !caddy && !loopback.has(host))
    throw new Error('MC_TRUST_PROXY=1 needs HOST=127.0.0.1, ::1 or localhost behind a proxy on the same machine')
  return { host, port, trustProxy }
}
const empty = z.strictObject({})
const machine = z.strictObject({ serverId })
const device = z.strictObject({ id })
const sensitive = z.strictObject({ confirm: z.literal(true) })
// A pending (not yet approved) account may only see itself, sign out or delete itself (MC-509).
const pendingRoutes = new Set(['profile', 'delete'])
const signInResults = new Set(['ok', 'pending', 'closed', 'blocked', 'taken', 'cancelled', 'failed'])
const loginRoutes = new Set([
  'google/start',
  'google/callback',
  'register/options',
  'register',
  'login/options',
  'login',
  'recover/options',
  'link/inspect',
  'link/confirm',
  'link/claim',
  // host/challenge stores nothing, so it counts with the other routes.
  'host/begin',
])

export function accountServer({
  store,
  origin,
  key,
  trustProxy = false,
  behindCaddy = false,
  google: googleClient,
  exchange,
  admins = [],
  service = { started: store.now() },
  passkeySignup = false,
}: {
  store: Store
  origin: string
  key: KeyObject
  /** Take the client address from the proxy's `X-Real-IP` header. */
  trustProxy?: boolean
  /** The earlier name of `trustProxy`. */
  behindCaddy?: boolean
  /** Google sign-in; without it `google/start` answers 503 (MC-509). */
  google?: GoogleClient
  /** Replaces the token request to Google (tests). */
  exchange?: Exchange
  /** Verified Google emails that administer the service. */
  admins?: Iterable<string>
  service?: Service
  /** New accounts and recovery with passkeys: off in service (Google only, MC-509), on in local fixtures. */
  passkeySignup?: boolean
}) {
  const url = new URL(origin)
  if (url.protocol !== 'https:' || url.origin !== origin || url.hostname.split('.').length < 2)
    throw new Error('Set a dedicated HTTPS origin')
  const passkeys = new Passkeys(store, origin)
  const devices = new Devices(store, key, origin)
  const google = googleClient ? new Google(store, origin, googleClient, exchange) : undefined
  const admin = new Admin(store, admins, service)
  const limiter = new Attempts()
  let pruned = 0
  function clientOf(req: IncomingMessage) {
    const address = trustProxy || behindCaddy ? req.headers['x-real-ip'] : req.socket.remoteAddress
    if (typeof address !== 'string') throw new Refusal(400)
    return digest(clientKey(address))
  }
  /** Finds or makes the account for a Google identity. Returns the sign-in result and, when it may sign in, the account. */
  function admit(person: Identity): { result: string; account?: string } {
    return store.transaction(() => {
      const now = store.now()
      // A link needs the passkey session that began it to be still signed in (MC-512).
      if (person.link && !(person.family && store.alive(person.family, person.link))) return { result: 'failed' }
      const isAdmin = admin.claim(person.email, person.sub)
      let row = store.one('SELECT account,status FROM members WHERE sub=?', person.sub)
      if (row && person.link && row.account !== person.link) return { result: 'taken' }
      if (!row && person.link) {
        // An account made with a passkey takes its first Google account and keeps everything it had.
        const linked = store.one('SELECT sub FROM members WHERE account=?', person.link)
        if (linked?.sub) return { result: 'taken' }
        if (!store.one('SELECT 1 FROM accounts WHERE id=?', person.link)) return { result: 'failed' }
        store.run(
          `INSERT INTO members(account,sub,email,name,status,created) VALUES(?,?,?,?,'active',NULL)
          ON CONFLICT(account) DO UPDATE SET sub=excluded.sub,email=excluded.email,name=excluded.name`,
          person.link,
          person.sub,
          person.email,
          person.name,
        )
        store.log(person.link, 'google-link')
        row = store.one('SELECT account,status FROM members WHERE sub=?', person.sub)
      }
      if (!row) {
        const mode = store.signup()
        if (!isAdmin && mode === 'closed') return { result: 'closed' }
        const account = random()
        // Passkey columns stay unique and unusable: a passkey id never contains ':'.
        store.run('INSERT INTO accounts VALUES(?,?,?,?,0)', account, digest(random()), 'google:' + account, '')
        store.run(
          'INSERT INTO members(account,sub,email,name,status,created) VALUES(?,?,?,?,?,?)',
          account,
          person.sub,
          person.email,
          person.name,
          isAdmin || mode === 'open' ? 'active' : 'pending',
          now,
        )
        store.log(account, 'register')
        row = store.one('SELECT account,status FROM members WHERE sub=?', person.sub)
      }
      const account = id.parse(row?.account)
      store.run('UPDATE members SET email=?,name=? WHERE account=?', person.email, person.name, account)
      let status = String(row?.status)
      if (isAdmin && status !== 'active') {
        store.run("UPDATE members SET status='active' WHERE account=?", account)
        status = 'active'
      }
      if (status === 'blocked') {
        store.log(account, 'blocked-sign-in')
        return { result: 'blocked' }
      }
      return { result: status === 'pending' ? 'pending' : 'ok', account }
    })
  }
  async function callback(req: IncomingMessage, res: ServerResponse) {
    const finish = (result: string, extra: string[] = []) => {
      res.statusCode = 303
      res.setHeader('Set-Cookie', [...extra, cookie('google', '', 0, 'Lax')])
      res.setHeader('Location', '/#signin=' + (signInResults.has(result) ? result : 'failed'))
      res.end()
    }
    try {
      limiter.take(clientOf(req) + 'login', 20, store.now())
    } catch {
      return finish('failed')
    }
    const query = new URL(req.url ?? '/', origin).searchParams
    if (!google) return finish('failed')
    if (query.get('error')) return finish('cancelled')
    let person: Identity
    try {
      person = await google.finish(query.get('state') ?? '', query.get('code') ?? '', readCookie(req, 'google'))
    } catch {
      store.refuse('denied')
      return finish('failed')
    }
    const { result, account } = admit(person)
    if (!account) return finish(result)
    // Google's redirect back is cross-site, so the Strict session cookies are rarely here: the flow names the session
    // this sign-in replaces (MC-512).
    store.logout(readCookie(req, 'access'), readCookie(req, 'refresh'))
    if (person.family) store.end(person.family)
    const pair = store.start(account)
    finish(result, [cookie('access', pair.access, accessLife), cookie('refresh', pair.refresh, refreshLife)])
  }
  async function dispatch(req: IncomingMessage, res: ServerResponse) {
    if (req.url === '/healthz' && req.method === 'GET') {
      store.one('SELECT 1 FROM accounts LIMIT 1')
      return { ok: true }
    }
    if (!req.url?.startsWith('/api/') || req.method !== 'POST' || req.url.includes('?')) throw new Refusal(404)
    const path = req.url.slice(5)
    const fromHost = path.startsWith('host/')
    if (fromHost) {
      if (req.headers.origin || req.headers.cookie || req.headers['sec-fetch-site']) throw new Refusal(403)
    } else {
      if (
        req.headers.origin !== origin ||
        req.headers['x-mighty-web'] !== '1' ||
        (req.headers['sec-fetch-site'] && req.headers['sec-fetch-site'] !== 'same-origin')
      )
        throw new Refusal(403)
      res.setHeader('Access-Control-Allow-Origin', origin)
      res.setHeader('Vary', 'Origin')
    }
    const now = store.now()
    const limited = loginRoutes.has(path)
    const client = clientOf(req)
    limiter.take(client + (limited ? 'login' : 'other'), limited ? 20 : 240, now)
    if (pruned + minute < now) {
      store.prune()
      pruned = now
    }
    const input = await readBody(req)
    if (fromHost) {
      const match = /^Bearer ([a-zA-Z0-9_-]{43})$/.exec(req.headers.authorization ?? '')
      if (!match?.[1]) throw new Refusal()
      const secretHash = digest(match[1])
      if (path === 'host/challenge') {
        empty.parse(input)
        return devices.challenge(secretHash)
      }
      if (path === 'host/begin') return devices.begin(input, secretHash, client)
      if (path === 'host/poll') return devices.poll(z.strictObject({ attempt: id }).parse(input).attempt, secretHash)
      if (path === 'host/sync' || path === 'host/unlink')
        return devices.sync(machine.parse(input).serverId, secretHash, path === 'host/unlink')
      throw new Refusal(404)
    }
    const flow = readCookie(req, 'flow')
    const access = readCookie(req, 'access'),
      refresh = readCookie(req, 'refresh')
    if (!passkeySignup && (path === 'register/options' || path === 'recover/options' || path === 'register'))
      throw new Refusal(404)
    switch (path) {
      case 'google/start': {
        empty.parse(input)
        if (!google) throw new Refusal(503)
        let link: string | null = null
        let family: string | null
        try {
          const session = store.authenticate(access)
          family = session.family
          if (!store.one('SELECT 1 FROM members WHERE account=? AND sub IS NOT NULL', session.account)) {
            // Linking Google to a passkey account needs a passkey sign-in just before, as deleting it does (MC-512).
            if (session.fresh + 5 * minute < now) throw new Refusal(403)
            link = session.account
          }
        } catch (error) {
          if (error instanceof Refusal && error.status === 403) throw error
          // Not signed in: a new or returning Google account. A refresh cookie still names the session it replaces.
          family = store.familyOf(refresh)
        }
        const { url: to, cookie: sealed } = google.begin(link, family)
        res.setHeader('Set-Cookie', cookie('google', sealed, flowLife, 'Lax'))
        return { url: to }
      }
      case 'register/options':
      case 'recover/options':
      case 'login/options': {
        const code =
          path === 'recover/options'
            ? z.strictObject({ code: z.string().regex(/^[A-Za-z0-9_-]{32}$/) }).parse(input).code
            : undefined
        if (!code) empty.parse(input)
        const { ticket, options } =
          path === 'login/options'
            ? await passkeys.beginLogin(client)
            : await passkeys.beginRegistration(code, client)
        res.setHeader('Set-Cookie', cookie('flow', ticket, 5 * minute))
        return options
      }
      case 'register': {
        const result = await passkeys.register(flow, input)
        store.logout(access, refresh)
        tokens(res, result.tokens)
        return { recovery: result.recovery }
      }
      case 'login': {
        const pair = await passkeys.login(flow, input)
        store.logout(access, refresh)
        tokens(res, pair)
        return { ok: true }
      }
      case 'refresh':
        empty.parse(input)
        tokens(res, store.rotate(refresh))
        return { ok: true }
      case 'logout':
        empty.parse(input)
        store.logout(access, refresh)
        tokens(res)
        return { ok: true }
    }
    const session = store.authenticate(access)
    const expectedAccount = req.headers['x-mighty-account']
    if (expectedAccount !== undefined && expectedAccount !== session.account) throw new Refusal(403)
    const status = store.status(session.account)
    if (status !== 'active' && !pendingRoutes.has(path)) throw new Refusal(403)
    if (path.startsWith('admin/')) {
      if (!admin.isAdmin(session.account)) throw new Refusal(403)
      switch (path) {
        case 'admin/overview':
          empty.parse(input)
          return admin.overview()
        case 'admin/accounts':
          empty.parse(input)
          return admin.accounts()
        case 'admin/account':
          return admin.act(input)
        case 'admin/signup':
          return admin.setSignup(input)
        default:
          throw new Refusal(404)
      }
    }
    switch (path) {
      case 'profile': {
        empty.parse(input)
        const member = store.one('SELECT email,name,sub FROM members WHERE account=?', session.account)
        return {
          ...devices.profile(session),
          email: typeof member?.email === 'string' ? member.email : null,
          name: typeof member?.name === 'string' ? member.name : null,
          status,
          admin: admin.isAdmin(session.account),
          google: typeof member?.sub === 'string',
        }
      }
      case 'device/register':
        return devices.register(session, input)
      case 'device/revoke':
        store.revoke(session.account, device.parse(input).id)
        return { ok: true }
      case 'certificate':
        return devices.certificate(session, machine.parse(input).serverId)
      case 'link/inspect':
        return devices.inspect(z.strictObject({ code: linkCode }).parse(input).code)
      case 'link/confirm': {
        const { code, fingerprint } = z.strictObject({ code: linkCode, fingerprint: id }).parse(input)
        devices.confirm(session, code, fingerprint)
        return { ok: true }
      }
      // MC-510: the web asks about every 4 s while its add card is open, so this counts with the other routes.
      case 'link/nearby':
        empty.parse(input)
        return devices.nearby(client)
      case 'link/claim': {
        const { ticket, fingerprint } = z.strictObject({ ticket: id, fingerprint: id }).parse(input)
        return devices.claim(session, ticket, fingerprint, client)
      }
      case 'unlink':
        store.run('DELETE FROM hosts WHERE account=? AND serverId=?', session.account, machine.parse(input).serverId)
        store.log(session.account, 'unlink')
        return { ok: true }
      case 'delete':
        sensitive.parse(input)
        if (session.fresh + 5 * minute < now) throw new Refusal(403)
        store.run('DELETE FROM accounts WHERE id=?', session.account)
        tokens(res)
        return { ok: true }
      default:
        throw new Refusal(404)
    }
  }
  const server = createServer({ requestTimeout: 15_000, headersTimeout: 10_000, maxHeaderSize: 8192 }, (req, res) => {
    res.setHeader('Content-Type', 'application/json')
    res.setHeader('Cache-Control', 'no-store')
    res.setHeader('X-Content-Type-Options', 'nosniff')
    // Google sends the browser back here with a top-level GET; it answers with a redirect to the page (MC-509).
    if (req.method === 'GET' && /^\/api\/google\/callback(\?|$)/.test(req.url ?? '')) {
      res.setHeader('Content-Type', 'text/plain')
      void callback(req, res).catch(() => {
        if (res.headersSent) return res.end()
        res.statusCode = 303
        res.setHeader('Location', '/#signin=failed')
        res.end()
      })
      return
    }
    void dispatch(req, res)
      .then((value) => res.end(JSON.stringify(value)))
      .catch((error: unknown) => {
        const status = error instanceof Refusal ? error.status : error instanceof z.ZodError ? 400 : 500
        res.statusCode = status
        if (status === 429) res.setHeader('Retry-After', '60')
        if (status === 401 || status === 429) {
          try {
            store.refuse(status === 429 ? 'rate-limit' : 'denied')
          } catch {
            /* preserve the original status */
          }
        }
        res.end(JSON.stringify({ error: status }))
      })
  })
  // Refusals counted since the last minute are written when the server stops.
  server.on('close', () => {
    try {
      store.flushRefusals()
    } catch {
      /* the database may already be closed */
    }
  })
  return server
}
