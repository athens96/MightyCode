import { expect, test, beforeEach, vi, afterEach } from 'vitest'
import { IDBFactory } from 'fake-indexeddb'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { digest, identity, pin } from '../src/identity'
import { loadAccount } from '../src/account'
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
