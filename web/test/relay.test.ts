import { once } from 'node:events'
import { createHash, hkdfSync } from 'node:crypto'
import { WebSocketServer } from 'ws'
import { x25519 } from '@noble/curves/ed25519'
import { afterEach, expect, test, vi } from 'vitest'
import { deriveForwardSecretSessionKey, MAXIMUM_FRAME, RelayCipher } from '../../mobile/src/api/relay/crypto'
import { type Failure, relay } from '../src/protocol'
import { openTunnel, parseInvitation } from '../src/relay'

const fill = (n: number, value: number) => new Uint8Array(n).fill(value)
const secret = fill(32, 0x11)
const ephemeral = fill(32, 0x22)
const publicKey = x25519.getPublicKey(secret)
const ephemeralKey = x25519.getPublicKey(ephemeral)
const serverNonce = fill(16, 0x55)
const encode = (b: Uint8Array) => Buffer.from(b).toString('base64')
const invitation = {
  web: 1,
  name: 'Studio',
  serverId: 'a'.repeat(64),
  platform: 'darwin',
  publicKey: encode(publicKey),
  relay,
  code: 'X'.repeat(43),
}
const token = 's'.repeat(43)

test('the browser build matches the mobile and host fs:1 vector', () => {
  const key = deriveForwardSecretSessionKey({
    clientSecretKey: fill(32, 0x33),
    hostStaticPublicKey: publicKey,
    hostEphemeralPublicKey: ephemeralKey,
    clientNonce: fill(16, 0x44),
    serverNonce,
  })
  expect(Buffer.from(key).toString('hex')).toBe('49e1f5131039cdaaf2d57605b329b5c034a2aca27343150760e556da99ad9690')
})
test('pasted invitations cannot override the relay or inject query parameters', () => {
  for (const extra of [
    { relay: relay + '.invalid' },
    { serverId: 'a&role=server' },
    { web: 0 },
    { url: 'https://example.org' },
  ]) {
    expect(() => parseInvitation(JSON.stringify({ ...invitation, ...extra }), 'browser')).toThrow('invalid')
  }
})

const servers = new Set<WebSocketServer>()
afterEach(async () => {
  for (const server of servers) {
    for (const client of server.clients) client.terminate()
    await new Promise<void>((done) => server.close(() => done()))
  }
  servers.clear()
})

async function local(mode: 'ok' | 'unsupported' | 'keyChanged' | 'denied', auth: { id?: string; token?: string; expires?: number } = {}) {
  const server = new WebSocketServer({ host: '127.0.0.1', port: 0 })
  servers.add(server)
  await once(server, 'listening')
  const address = server.address()
  if (typeof address !== 'object' || !address) throw new Error('no address')
  const wire: string[] = []
  const kinds: string[] = []
  // Requests to `/hold…` are answered only on `release()`; every frame after the handshake is noted in `seen`.
  const seen: unknown[] = []
  const held: (() => void)[] = []
  let open = 0
  let most = 0
  // A frame the computer sends on its own.
  let push = (_: object) => {}
  const release = (count = held.length) => held.splice(0, count).forEach((reply) => reply())
  server.on('connection', (socket) => {
    let host: RelayCipher | undefined
    socket.on('message', (raw, binary) => {
      wire.push(raw.toString())
      if (!binary) {
        const hello = JSON.parse(raw.toString())
        const client = Buffer.from(hello.clientKey, 'base64')
        const nonce = Buffer.from(hello.nonce, 'base64')
        const transcript = createHash('sha256')
          .update('mighty-relay-fs-v1')
          .update(client)
          .update(publicKey)
          .update(ephemeralKey)
          .update(nonce)
          .update(serverNonce)
          .digest()
        const shared = Buffer.concat([
          x25519.getSharedSecret(secret, client),
          x25519.getSharedSecret(ephemeral, client),
        ])
        const key = hkdfSync(
          'sha256',
          shared,
          Buffer.concat([nonce, serverNonce]),
          Buffer.concat([Buffer.from('mightyclaude-relay-fs-v1'), transcript]),
          32,
        )
        const cipher = (host = new RelayCipher(new Uint8Array(key), 2, 1, true))
        push = (frame) => socket.send(cipher.sealJson(frame))
        socket.send(
          JSON.stringify({
            type: 'ready',
            v: 1,
            web: mode === 'unsupported' ? undefined : 1,
            serverKey: encode(mode === 'keyChanged' ? ephemeralKey : publicKey),
            ephemeralKey: encode(ephemeralKey),
            nonce: encode(serverNonce),
          }),
        )
      } else if (host) {
        const value = JSON.parse(
          Buffer.from(host.open(new Uint8Array(Buffer.from(raw.toString('base64'), 'base64')))).toString(),
        )
        if (value.type === 'auth') {
          kinds.push(value.role + '.' + value.credentials.kind)
          if (mode === 'denied') return socket.send(host.sealJson({ type: 'auth_error', reason: 'denied' }))
          if (value.credentials.code === invitation.code) socket.send(host.sealJson({ type: 'auth_pending', phone: true }))
          socket.send(
            host.sealJson({
              type: 'auth_ok',
              role: 'web',
              id: 'Y'.repeat(43),
              token,
              expires: Math.floor(Date.now() / 1000) + 300,
              ...auth,
            }),
          )
        } else if (value.type) seen.push(value)
        else if (value.path?.startsWith('/hold')) {
          seen.push(value.path)
          most = Math.max(most, ++open)
          const cipher = host
          held.push(() => {
            open--
            socket.send(cipher.sealJson({ id: value.id, status: 200, body: value.path }))
          })
        } else {
          seen.push(value.path)
          if (value.path === '/silent') return
          most = Math.max(most, open + 1)
          socket.send(host.sealJson({ id: value.id, status: 200, body: { received: value.body } }))
        }
      }
    })
  })
  const events = {
    pendingCount: 0,
    phone: undefined as boolean | undefined,
    pending(phone?: boolean) {
      this.pendingCount++
      this.phone = phone
    },
    closed(_: Failure) {},
    notify() {},
  }
  const target = parseInvitation(JSON.stringify(invitation), 'Web test')
  const connect = () =>
    openTunnel({
      ...target,
      events,
      signal: new AbortController().signal,
      open: (url) => {
        wire.push(url)
        return new WebSocket(url.replace(relay, 'ws://127.0.0.1:' + address.port))
      },
    })
  return { connect, wire, kinds, events, seen, release, push: (frame: object) => push(frame), most: () => most }
}

test('only ciphertext crosses the relay, reconnect presents a web token', async () => {
  const { connect, wire, kinds, events } = await local('ok')
  const pipe = await connect()
  const body = { text: 'private contents of a task' }
  expect(await pipe.request('POST', '/m1/sessions/s1/submit', body)).toEqual({ received: body })
  pipe.close()
  const second = await connect()
  second.close()
  expect(events.pendingCount).toBe(1)
  expect(events.phone).toBe(true)
  expect(kinds).toEqual(['web.pair', 'web.token'])
  for (const sensitive of [token, invitation.code, body.text, '/m1/sessions', 'Web test'])
    expect(wire.join('')).not.toContain(sensitive)
})
test('a silent request reports slow, then a permanently stuck link can be reconnected without replay', async () => {
  const { connect, events, kinds, seen } = await local('ok')
  const closed = vi.spyOn(events, 'closed')
  const pipe = await connect()
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'], shouldClearNativeTimers: true })
  try {
    const silent = pipe.request('POST', '/silent')
    const result = expect(silent).rejects.toMatchObject({ reason: 'slow' })
    await vi.advanceTimersByTimeAsync(30_000)
    await result
    expect(closed).not.toHaveBeenCalled()
    expect(await pipe.request('GET', '/m1/info')).toEqual({ received: undefined })
    await vi.advanceTimersByTimeAsync(30_000)
    expect(closed).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ reason: 'offline' }))
    await expect(pipe.request('GET', '/m1/info')).rejects.toMatchObject({ reason: 'offline' })
  } finally {
    vi.useRealTimers()
    pipe.close()
  }
  const second = await connect()
  expect(kinds).toEqual(['web.pair', 'web.token'])
  expect(await second.request('GET', '/m1/state')).toEqual({ received: undefined })
  expect(seen).toEqual(['/silent', '/m1/info', '/m1/state'])
  second.close()
})
test.each(['keyChanged', 'unsupported', 'denied'] as const)('stops on %s without a role fallback', async (mode) => {
  const { connect, kinds } = await local(mode)
  await expect(connect()).rejects.toThrow(mode)
  expect(kinds).toEqual(mode === 'denied' ? ['web.pair'] : [])
})

test('a ninth request waits in the tab instead of failing, and a baseline read always has a place (MC-514)', async () => {
  const { connect, seen, release, most } = await local('ok')
  const pipe = await connect()
  const holds = () => seen.filter((path) => String(path).startsWith('/hold'))
  try {
    const reads = Array.from({ length: 10 }, (_, i) => pipe.request('GET', '/hold/' + i))
    expect(await pipe.request('GET', '/m1/state')).toEqual({ received: undefined })
    // Seven at the computer, three waiting: the eighth place stays free for the state, which the socket's order puts after them.
    expect(holds()).toHaveLength(7)
    expect(seen.at(-1)).toBe('/m1/state')
    release()
    await vi.waitFor(() => expect(holds()).toHaveLength(10), 5000)
    release()
    expect(await Promise.all(reads)).toEqual(Array.from({ length: 10 }, (_, i) => '/hold/' + i))
    expect(most()).toBeLessThanOrEqual(8)
  } finally {
    pipe.close()
  }
})
test('a timed-out write still occupies its place until the late reply, reserving the eighth for state', async () => {
  const { connect, seen, release, most } = await local('ok')
  const pipe = await connect()
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  try {
    const write = expect(pipe.request('POST', '/hold/write')).rejects.toMatchObject({ reason: 'slow' })
    await vi.advanceTimersByTimeAsync(5000)
    const reads = Promise.allSettled(Array.from({ length: 6 }, (_, i) => pipe.request('GET', '/hold/' + i)))
    const next = pipe.request('GET', '/hold/next').catch(() => undefined)
    await vi.advanceTimersByTimeAsync(25_000)
    await write
    expect(await pipe.request('GET', '/m1/state')).toEqual({ received: undefined })
    expect(most()).toBe(8)
    expect(seen).not.toContain('/hold/next')
    release(1)
    await vi.waitFor(() => expect(seen).toContain('/hold/next'), 5000)
    release()
    expect(await next).toBe('/hold/next')
    expect((await reads).every((read) => read.status === 'fulfilled')).toBe(true)
    await vi.advanceTimersByTimeAsync(30_000)
    expect(await pipe.request('GET', '/m1/info')).toEqual({ received: undefined })
    expect(seen.filter((path) => path === '/hold/write')).toHaveLength(1)
  } finally {
    vi.useRealTimers()
    pipe.close()
  }
})
test('a read that waits for a place past its deadline is refused as busy, and the link stays (MC-514)', async () => {
  const { connect, seen, release } = await local('ok')
  const pipe = await connect()
  try {
    for (let i = 0; i < 7; i++) void pipe.request('GET', '/hold/' + i).catch(() => {})
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const late = pipe.request('GET', '/hold/late')
    const result = expect(late).rejects.toMatchObject({ reason: 'busy', status: 429 })
    await vi.advanceTimersByTimeAsync(30_000)
    await result
  } finally {
    vi.useRealTimers()
  }
  release()
  expect(await pipe.request('GET', '/m1/state')).toEqual({ received: undefined })
  expect(seen).not.toContain('/hold/late')
  pipe.close()
})
test('the tab tells the computer when it is hidden or shown, in a typed frame (MC-514)', async () => {
  const { connect, seen } = await local('ok')
  const pipe = await connect()
  pipe.hidden?.(true)
  pipe.hidden?.(false)
  // Its answer comes after the frames before it arrived.
  await pipe.request('GET', '/m1/info')
  expect(seen).toEqual([{ type: 'visibility', hidden: true }, { type: 'visibility', hidden: false }, '/m1/info'])
  pipe.close()
})

test('a computer that ends the access ends the link, and a request still out learns why', async () => {
  const { connect, events, push } = await local('ok')
  const closed = vi.spyOn(events, 'closed')
  const pipe = await connect()
  const silent = expect(pipe.request('POST', '/silent')).rejects.toMatchObject({ reason: 'revoked' })
  push({ type: 'revoked' })
  await silent
  expect(closed).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ reason: 'revoked' }))
  await expect(pipe.request('GET', '/m1/info')).rejects.toMatchObject({ reason: 'offline' })
})
test('access that ran out never opens a link, and an open link ends with its access', async () => {
  const late = await local('ok', { expires: Math.floor(Date.now() / 1000) - 1 })
  await expect(late.connect()).rejects.toMatchObject({ reason: 'revoked' })

  const { connect, events } = await local('ok')
  const closed = vi.spyOn(events, 'closed')
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  try {
    await connect()
    await vi.advanceTimersByTimeAsync(300_000)
    expect(closed).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ reason: 'revoked' }))
  } finally {
    vi.useRealTimers()
  }
})
test('a request larger than a frame is refused here, and the link goes on', async () => {
  const { connect, seen } = await local('ok')
  const pipe = await connect()
  const large = pipe.request('POST', '/large', { text: 'x'.repeat(MAXIMUM_FRAME) })
  await expect(large).rejects.toMatchObject({ reason: 'large', status: 413 })
  expect(await pipe.request('GET', '/m1/info')).toEqual({ received: undefined })
  expect(seen).toEqual(['/m1/info'])
  pipe.close()
})
test('a reconnect that comes back as another browser is refused', async () => {
  const auth: { id?: string; token?: string } = {}
  const { connect } = await local('ok', auth)
  const pipe = await connect()
  pipe.close()
  auth.id = 'Z'.repeat(43)
  auth.token = undefined
  await expect(connect()).rejects.toMatchObject({ reason: 'protocol' })
})
test('a pasted code is not presented once its five minutes are over', async () => {
  const { connect, kinds } = await local('ok')
  const now = Date.now()
  vi.spyOn(Date, 'now').mockReturnValue(now + 300_000)
  try {
    await expect(connect()).rejects.toMatchObject({ reason: 'invalid' })
  } finally {
    vi.restoreAllMocks()
  }
  expect(kinds).toEqual([])
})
