import { startAuthentication, startRegistration } from '@simplewebauthn/browser'
import { z } from 'zod'
import { exclusive, identity, pin } from './identity'
import { computer, Failure, type Computer } from './protocol'
import type { Proof } from './relay'
import { w } from './i18n'

const id = z.string().regex(/^[a-zA-Z0-9_-]{43}$/)
const bytes = z.string().regex(/^[a-zA-Z0-9_-]+$/)
const recovery = z.string().regex(/^[a-zA-Z0-9_-]{32}$/)
const ok = z.object({ ok: z.literal(true) })
const machine = computer.extend({ fingerprint: id })
const preview = machine.omit({ lastSeen: true })
// MC-510: the computers that began linking from this browser's network client. `expires` and `now` are Unix seconds.
const nearby = z.object({
  now: z.number(),
  computers: z
    .object({
      ticket: id,
      name: computer.shape.name,
      platform: computer.shape.platform,
      fingerprint: id,
      expires: z.number(),
    })
    .array()
    .max(3),
})
const profile = z.object({
  account: id,
  device: id.nullable(),
  challenge: id,
  computers: machine.array(),
  devices: z.array(z.object({ id, name: z.string(), seen: z.number().int() })),
  // MC-509: an older account server sends none of these, and every account it has is active.
  email: z.string().max(320).nullable().default(null),
  name: z.string().max(200).nullable().default(null),
  status: z.enum(['active', 'pending', 'blocked']).default('active'),
  admin: z.boolean().default(false),
  google: z.boolean().default(false),
})
const ticket = z.object({
  certificate: z
    .string()
    .regex(/^[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]+$/)
    .max(4096),
  expires: z.number().int(),
})
export type Preview = z.infer<typeof preview>
export type Nearby = z.infer<typeof nearby>
export type Account = Awaited<ReturnType<typeof activate>>
/** A Google account the administrator has not approved yet, or one they blocked: it may see only its own profile. */
export type Standing = { status: 'pending' | 'blocked'; account: string; email: string | null; name: string | null }
export class Unauthorized extends Failure {
  constructor() {
    super('signInAgain', 401)
  }
}

async function request<T>(path: string, result: z.ZodType<T>, input: unknown = {}, account?: string): Promise<T> {
  let response: Response
  try {
    response = await fetch('/api/' + path, {
      method: 'POST',
      cache: 'no-store',
      credentials: 'same-origin',
      mode: 'same-origin',
      // Under the page's no-referrer policy a same-origin POST carries `Origin: null` by the Fetch standard. Safari does so and the
      // account server refuses it; Chrome sends the origin regardless (MC-534).
      referrerPolicy: 'same-origin',
      redirect: 'error',
      headers: {
        'Content-Type': 'application/json',
        'X-Mighty-Web': '1',
        ...(account ? { 'X-Mighty-Account': account } : {}),
      },
      body: JSON.stringify(input),
      signal: AbortSignal.timeout(12000),
    })
  } catch {
    throw new Failure('authOffline')
  }
  if (response.status === 401) throw new Unauthorized()
  if (response.status === 503 && path === 'google/start') throw new Failure('googleOff')
  if (response.status === 409 && path === 'admin/account') throw new Failure('protectedAccount')
  if (response.status === 429) throw new Failure('busy')
  // Deleting the account and linking Google to it need a sign-in within the last 5 minutes (MC-512).
  if (response.status === 403)
    throw new Failure(path === 'delete' || path === 'google/start' ? 'signInAgain' : 'revoked')
  if (response.status === 404 || response.status === 409)
    throw new Failure(path.startsWith('link/') ? (response.status === 404 ? 'linkExpired' : 'linkConflict') : 'gone')
  if (!response.ok) throw new Failure(response.status >= 500 ? 'authOffline' : 'failed')
  if (!response.headers.get('content-type')?.includes('application/json')) throw new Failure('authOffline')
  return result.parse(await response.json())
}

// Refresh only an expired API session, once across tabs. No m1 action uses this path.
async function authenticated<T>(path: string, result: z.ZodType<T>, input: unknown = {}, account?: string) {
  try {
    return await request(path, result, input, account)
  } catch (error) {
    if (!(error instanceof Unauthorized)) throw error
    const current = await exclusive('cookies', async () => {
      try {
        return await request('profile', profile)
      } catch (retry) {
        if (!(retry instanceof Unauthorized)) throw retry
      }
      await request('refresh', ok)
      return request('profile', profile)
    })
    if (account && current.account !== account) throw new Unauthorized()
    if (path === 'profile') return result.parse(current)
    return request(path, result, input, account)
  }
}

const limits = { challenge: bytes, timeout: z.number().optional() }
export async function signIn() {
  const options = await request(
    'login/options',
    z.object({ ...limits, rpId: z.literal(location.hostname), userVerification: z.literal('required') }),
  )
  const result = await startAuthentication({ optionsJSON: options })
  await request('login', ok, result)
}

// The page no longer creates passkey accounts (MC-509); web/qa/loopback.mjs still makes its test account this way.
export async function register() {
  const options = await request(
    'register/options',
    z.object({
      ...limits,
      rp: z.object({ name: z.string(), id: z.literal(location.hostname) }),
      user: z.object({ name: z.string(), displayName: z.string(), id: bytes }),
      pubKeyCredParams: z.array(z.object({ type: z.literal('public-key'), alg: z.number().int() })),
      authenticatorSelection: z.object({ residentKey: z.literal('required'), userVerification: z.literal('required') }),
      attestation: z.literal('none').optional(),
    }),
  )
  const result = await startRegistration({ optionsJSON: options })
  return (await request('register', z.object({ recovery }), result)).recovery
}

/** Sends the page to Google. Signed in, the account server links that Google account to this one. */
export async function google(account?: string) {
  const { url } = await (account ? authenticated : request)('google/start', z.object({ url: z.string().url() }), {}, account)
  if (new URL(url).protocol !== 'https:') throw new Failure('protocol')
  location.assign(url)
}

export function signOut() {
  return request('logout', ok)
}

const results = ['ok', 'pending', 'closed', 'blocked', 'taken', 'cancelled', 'failed'] as const
export type SignInResult = (typeof results)[number]
/** The result the Google callback leaves in `#signin=…`, read once and taken out of the address and history. */
export function takeSignInResult(): SignInResult | undefined {
  const match = /^#signin=([a-z]+)$/.exec(location.hash)
  if (!match) return
  history.replaceState(history.state, '', location.pathname + location.search)
  return results.find((r) => r === match[1])
}

/**
 * `#add-computer`, which the app opens to add itself (MC-510), read once and taken out of the address and history.
 * It carries no code or token: the account server finds the computer by the network client that began it.
 */
export function takeAddComputer() {
  if (location.hash !== '#add-computer') return false
  history.replaceState(history.state, '', location.pathname + location.search)
  return true
}

const counts = z.number().int().nonnegative()
const overview = z.object({
  release: z.string().max(100).nullable(),
  started: z.number(),
  now: z.number(),
  node: z.string().max(100),
  runtime: z.string().max(100).optional(),
  dbBytes: counts,
  backup: z.object({ last: z.number().nullable(), count: counts }),
  signup: z.enum(['open', 'approval', 'closed']),
  accounts: z.object({ total: counts, active: counts, pending: counts, blocked: counts }),
  hosts: counts,
  devices: counts,
  sessions: counts,
  events: z.object({ signIn: counts, denied: counts, rateLimit: counts }),
})
const member = z.object({
  id: z.string().max(200),
  email: z.string().max(320).nullable(),
  name: z.string().max(200).nullable(),
  status: z.enum(['active', 'pending', 'blocked']),
  admin: z.boolean(),
  created: z.number().nullable(),
  seen: z.number().nullable(),
  hosts: counts,
  devices: counts,
  google: z.boolean(),
})
export type Overview = z.infer<typeof overview>
export type Member = z.infer<typeof member>
export type SignUp = Overview['signup']
export type Action = 'approve' | 'block' | 'unblock' | 'signout' | 'delete'
/** The administrator's calls (MC-509). The account server answers 403 to everyone else. */
export function administer(account: string) {
  return {
    overview: () => authenticated('admin/overview', overview, {}, account),
    accounts: async () => (await authenticated('admin/accounts', z.object({ accounts: member.array() }), {}, account)).accounts,
    act: (id: string, action: Action) =>
      authenticated('admin/account', ok, action === 'delete' ? { id, action, confirm: true } : { id, action }, account),
    signup: (mode: SignUp) => authenticated('admin/signup', ok, { mode }, account),
  }
}
export type Administer = ReturnType<typeof administer>

export async function loadAccount(): Promise<Account | Standing> {
  return exclusive('profile', async () => {
    const p = await authenticated('profile', profile)
    // Until the administrator approves it, the account server refuses every other call (MC-509).
    if (p.status !== 'active') return { status: p.status, account: p.account, email: p.email, name: p.name }
    return activate({ ...p, status: p.status })
  })
}

async function activate(p: z.infer<typeof profile> & { status: 'active' }) {
  const { account } = p
  const key = await identity(
    account,
    p.device,
    p.devices.map((d) => d.id),
  )
  const known = p.devices.find((d) => d.id === key.device)
  const name = known?.name ?? w('web') + ' · ' + key.device.slice(0, 6)
  const device = await authenticated(
    'device/register',
    z.object({ id }),
    {
      name,
      key: key.point,
      signature: await key.sign(p.challenge),
    },
    account,
  )
  if (device.id !== key.device) throw new Failure('revoked')
  if (!known) p.devices.unshift({ id: device.id, name, seen: Date.now() })
  const certificates = new Map<string, z.infer<typeof ticket>>()
  return {
    ...p,
    device: device.id,
    inspect: (code: string) => authenticated('link/inspect', preview, { code }, account),
    async confirm(code: string, host: Preview) {
      await authenticated('link/confirm', ok, { code, fingerprint: host.fingerprint }, account)
      await pin(account, host, host.fingerprint, true)
    },
    nearby: () => authenticated('link/nearby', nearby, {}, account),
    /** Adds a computer from `nearby` that the person chose, and pins its key like a confirmed code. */
    async claim(ticket: string, fingerprint: string) {
      const host = await authenticated('link/claim', preview, { ticket, fingerprint }, account)
      if (host.fingerprint !== fingerprint) throw new Failure('keyChanged')
      await pin(account, host, host.fingerprint, true)
      return host
    },
    revoke: (id: string) => authenticated('device/revoke', ok, { id }, account),
    unlink: (serverId: string) => authenticated('unlink', ok, { serverId }, account),
    remove: () => authenticated('delete', ok, { confirm: true }, account),
    async proof(host: Computer): Promise<Proof> {
      const machine = p.computers.find((c) => c.serverId === host.serverId)
      if (!machine || machine.publicKey !== host.publicKey) throw new Failure('keyChanged')
      await pin(account, host, machine.fingerprint)
      const { serverId } = host
      let cert = certificates.get(serverId)
      try {
        cert = await authenticated('certificate', ticket, { serverId }, account)
        certificates.set(serverId, cert)
      } catch (error) {
        if (!(error instanceof Failure) || error.reason !== 'authOffline' || !cert) {
          certificates.delete(serverId)
          throw error
        }
      }
      if (cert.expires * 1000 <= Date.now()) throw new Failure('signInAgain')
      const { certificate } = cert
      return {
        async present({ nonce, clientKey }) {
          const text = ['mighty-web-proof-v1', serverId, nonce, clientKey, certificate].join('\n')
          return { kind: 'certificate', name, certificate, proof: await key.sign(text) }
        },
        remember(auth) {
          if (auth.id !== device.id || auth.token) throw new Failure('protocol')
        },
      }
    },
  }
}
