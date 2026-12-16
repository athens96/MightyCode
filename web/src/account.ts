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
const profile = z.object({
  account: id,
  device: id.nullable(),
  challenge: id,
  computers: machine.array(),
  devices: z.array(z.object({ id, name: z.string(), seen: z.number().int() })),
})
const ticket = z.object({
  certificate: z
    .string()
    .regex(/^[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]+$/)
    .max(4096),
  expires: z.number().int(),
})
export type Preview = z.infer<typeof preview>
export type Account = Awaited<ReturnType<typeof loadAccount>>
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
  if (response.status === 429) throw new Failure('busy')
  if (response.status === 403) throw new Failure(path === 'delete' ? 'signInAgain' : 'revoked')
  if (response.status === 404 || response.status === 409)
    throw new Failure(path.startsWith('link/') ? 'invalid' : 'gone')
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

export async function register(code?: string) {
  const options = await request(
    code ? 'recover/options' : 'register/options',
    z.object({
      ...limits,
      rp: z.object({ name: z.string(), id: z.literal(location.hostname) }),
      user: z.object({ name: z.string(), displayName: z.string(), id: bytes }),
      pubKeyCredParams: z.array(z.object({ type: z.literal('public-key'), alg: z.number().int() })),
      authenticatorSelection: z.object({ residentKey: z.literal('required'), userVerification: z.literal('required') }),
      attestation: z.literal('none').optional(),
    }),
    code ? { code: recovery.parse(code) } : {},
  )
  const result = await startRegistration({ optionsJSON: options })
  return (await request('register', z.object({ recovery }), result)).recovery
}

export function signOut() {
  return request('logout', ok)
}

export async function loadAccount() {
  return exclusive('profile', async () => {
    const p = await authenticated('profile', profile)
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
  })
}
