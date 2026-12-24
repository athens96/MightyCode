import { expect, test, beforeEach, vi, afterEach } from 'vitest'
import { IDBFactory } from 'fake-indexeddb'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { digest, identity, pin } from '../src/identity'
import { administer, google, loadAccount, takeSignInResult } from '../src/account'
import { computer } from '../src/protocol'

beforeEach(() => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  vi.stubGlobal('navigator', { locks: { request: (_name: string, fn: () => Promise<unknown>) => fn() } })
})
afterEach(() => vi.unstubAllGlobals())

const host = computer.parse(fixture.computers[0])
const account = 'a'.repeat(43)
const fingerprint = (publicKey: string) => digest(Buffer.from(publicKey, 'base64'))

test('a non-exportable browser key survives refresh, is per account and changes after revocation', async () => {
  const initial = await identity(account, null, [])
  const reload = await identity(account, initial.device, [initial.device])
  expect(reload.point).toBe(initial.point)
  expect((await identity(account, null, [initial.device])).device).toBe(initial.device)
  expect((await identity('another', null, [])).device).not.toBe(initial.device)
  expect((await identity(account, null, [])).device).not.toBe(initial.device)
  await expect(identity(account, initial.device, [initial.device])).rejects.toMatchObject({ reason: 'signInAgain' })
})
test('another computer key for the same server needs an explicit fingerprint confirmation', async () => {
  const original = await fingerprint(host.publicKey)
  await pin(account, host, original)
  const changed = { ...host, publicKey: computer.parse(fixture.computers[1]).publicKey }
  const hash = await fingerprint(changed.publicKey)
  await expect(pin(account, changed, original, true)).rejects.toMatchObject({ reason: 'keyChanged' })
  await expect(pin(account, changed, hash)).rejects.toMatchObject({ reason: 'keyChanged' })
  await pin(account, changed, hash, true)
  await pin(account, changed, hash)
})
test('a challenge signature and handshake proof verify with the advertised P-256 key and never go in URLs', async () => {
  let point = '',
    signature = '',
    offline = false,
    valid = false
  const challenge = 'z'.repeat(43)
  const certificate = 'test.signature'
  const api = vi.fn(async (path: string, options: RequestInit) => {
    expect(options).toMatchObject({
      method: 'POST',
      credentials: 'same-origin',
      cache: 'no-store',
      redirect: 'error',
      mode: 'same-origin',
      referrerPolicy: 'same-origin', // else Safari sends `Origin: null` and the server refuses it (MC-534)
    })
    expect(path).not.toContain('?')
    if (offline) throw new TypeError()
    switch (path) {
      case '/api/refresh':
        valid = true
        return Response.json({ ok: true })
      case '/api/profile':
        return valid
          ? Response.json({
              account,
              device: null,
              devices: [],
              challenge,
              computers: [{ ...host, fingerprint: await fingerprint(host.publicKey) }],
            })
          : Response.json({}, { status: 401 })
      case '/api/device/register': {
        const body = JSON.parse(String(options.body))
        point = body.key
        signature = body.signature
        return Response.json({ id: await digest(Buffer.from(point, 'base64url')) })
      }
      case '/api/certificate':
        return Response.json({ certificate, expires: Math.floor(Date.now() / 1000) + 100 })
      default:
        throw Error('Unexpected account call')
    }
  })
  vi.stubGlobal('fetch', api)
  const login = await loadAccount()
  if (login.status !== 'active') throw Error('expected an active account')
  expect(api.mock.calls.filter(([p]) => p === '/api/refresh')).toHaveLength(1)
  const publicKey = await crypto.subtle.importKey(
    'raw',
    Buffer.from(point, 'base64url'),
    { name: 'ECDSA', namedCurve: 'P-256' },
    false,
    ['verify'],
  )
  const check = (message: string, value: string) =>
    crypto.subtle.verify(
      { name: 'ECDSA', hash: 'SHA-256' },
      publicKey,
      Buffer.from(value, 'base64url'),
      new TextEncoder().encode(message),
    )
  expect(await check(challenge, signature)).toBe(true)
  const proof = await login.proof(host)
  const result = await proof.present({ nonce: 'nonce', clientKey: 'key' })
  if (result.kind !== 'certificate') throw Error('expected a certificate')
  expect(
    await check(['mighty-web-proof-v1', host.serverId, 'nonce', 'key', certificate].join('\n'), result.proof),
  ).toBe(true)
  expect(await check('different', result.proof)).toBe(false)
  offline = true
  await login.proof(host)
  vi.spyOn(Date, 'now').mockReturnValue(Date.now() + 101000)
  try {
    await expect(login.proof(host)).rejects.toMatchObject({ reason: 'signInAgain' })
  } finally {
    vi.restoreAllMocks()
  }
})

function server(reply: (path: string, body: Record<string, unknown>) => Response) {
  const api = vi.fn(async (path: string, options: RequestInit) => {
    expect(options).toMatchObject({ method: 'POST', credentials: 'same-origin', redirect: 'error' })
    expect(path).not.toContain('?')
    return reply(path, JSON.parse(String(options.body)))
  })
  vi.stubGlobal('fetch', api)
  return api
}
const profile = {
  account,
  device: null,
  devices: [],
  challenge: 'z'.repeat(43),
  computers: [],
  email: 'new@example.com',
  name: 'New',
  admin: false,
  google: true,
}

test('a pending or blocked account loads only its profile, never a device key', async () => {
  for (const status of ['pending', 'blocked'] as const) {
    const api = server(() => Response.json({ ...profile, status }))
    expect(await loadAccount()).toEqual({ status, account, email: 'new@example.com', name: 'New' })
    expect(api.mock.calls.map(([p]) => p)).toEqual(['/api/profile'])
  }
})

test('Google sign-in goes to the address the account server gives, and says when Google is not set up', async () => {
  const assign = vi.fn()
  vi.stubGlobal('location', { assign })
  const api = server(() => Response.json({ url: 'https://accounts.google.com/o/oauth2/v2/auth?state=s' }))
  await google()
  expect(assign).toHaveBeenCalledWith('https://accounts.google.com/o/oauth2/v2/auth?state=s')
  expect(api.mock.calls[0]?.[0]).toBe('/api/google/start')
  expect((api.mock.calls[0]?.[1].headers as Record<string, string>)['X-Mighty-Account']).toBeUndefined()
  await google(account)
  expect((api.mock.calls[1]?.[1].headers as Record<string, string>)['X-Mighty-Account']).toBe(account)
  server(() => Response.json({ url: 'javascript:alert(1)' }))
  await expect(google()).rejects.toMatchObject({ reason: 'protocol' })
  server(() => Response.json({ error: 503 }, { status: 503 }))
  await expect(google()).rejects.toMatchObject({ reason: 'googleOff' })
  // Linking Google long after the passkey sign-in: the account server asks for a new sign-in (MC-512).
  server(() => Response.json({ error: 403 }, { status: 403 }))
  await expect(google(account)).rejects.toMatchObject({ reason: 'signInAgain' })
  expect(assign).toHaveBeenCalledTimes(2)
})

test('the #signin result is read once and leaves no trace in the address or history', () => {
  const replaceState = vi.fn()
  vi.stubGlobal('history', { state: null, replaceState })
  vi.stubGlobal('location', { hash: '#signin=closed', pathname: '/', search: '' })
  expect(takeSignInResult()).toBe('closed')
  expect(replaceState).toHaveBeenCalledWith(null, '', '/')
  vi.stubGlobal('location', { hash: '#signin=whatever', pathname: '/', search: '' })
  expect(takeSignInResult()).toBeUndefined()
  expect(replaceState).toHaveBeenCalledTimes(2)
  vi.stubGlobal('location', { hash: '#other', pathname: '/', search: '' })
  expect(takeSignInResult()).toBeUndefined()
  expect(replaceState).toHaveBeenCalledTimes(2)
})

test('the administrator calls send exactly the bodies the account server expects', async () => {
  const sent: [string, unknown][] = []
  server((path, body) => {
    sent.push([path, body])
    if (path === '/api/admin/accounts') return Response.json({ accounts: [] })
    if (path === '/api/admin/account' && body.id === 'owner')
      return Response.json({ error: 409 }, { status: 409 })
    return Response.json({ ok: true })
  })
  const admin = administer(account)
  expect(await admin.accounts()).toEqual([])
  await admin.act('x', 'approve')
  await admin.act('x', 'delete')
  await admin.signup('closed')
  await expect(admin.act('owner', 'block')).rejects.toMatchObject({ reason: 'protectedAccount' })
  expect(sent).toEqual([
    ['/api/admin/accounts', {}],
    ['/api/admin/account', { id: 'x', action: 'approve' }],
    ['/api/admin/account', { id: 'x', action: 'delete', confirm: true }],
    ['/api/admin/signup', { mode: 'closed' }],
    ['/api/admin/account', { id: 'owner', action: 'block' }],
  ])
})
