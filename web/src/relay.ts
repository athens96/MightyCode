import { z } from 'zod'
import {
  deriveForwardSecretSessionKey,
  generateHandshakeNonce,
  generateKeyPair,
  fromBase64,
  toBase64,
  RelayCipher,
  DIRECTION_CLIENT_TO_HOST,
  DIRECTION_HOST_TO_CLIENT,
  MAXIMUM_FRAME,
  NONCE_LENGTH,
  TAG_LENGTH,
} from '../../mobile/src/api/relay/crypto'
import {
  computer,
  publicKey,
  Failure,
  relay,
  type Computer,
  type ConnectionEvents,
  type Pipe,
  type Problem,
} from './protocol'

const token = z.string().regex(/^[a-zA-Z0-9_-]{43}$/)
const invitation = computer
  .omit({ lastSeen: true })
  .extend({
    web: z.literal(1),
    relay: z.literal(relay),
    code: token,
  })
  .strict()
const ready = z.object({
  type: z.literal('ready'),
  v: z.literal(1),
  web: z.literal(1),
  serverKey: publicKey,
  nonce: z.string().regex(/^[a-zA-Z0-9+/]{22}==$/),
  ephemeralKey: publicKey,
})
const accepted = z.object({
  type: z.literal('auth_ok'),
  role: z.literal('web'),
  id: token,
  expires: z.number().int(),
  token: token.nullish(),
})
const denial = z.enum(['invalid', 'revoked', 'denied', 'keyChanged', 'busy', 'timeout', 'failed', 'unsupported'])
const reply = z.object({ id: z.string(), status: z.number().int(), body: z.unknown() })
const notice = z.object({ scope: z.string(), revision: z.number().int() })

type Challenge = { nonce: string; clientKey: string }
type Credentials =
  | { kind: 'pair'; code: string; name: string }
  | { kind: 'token'; id: string; token: string }
  | { kind: 'certificate'; certificate: string; proof: string; name: string }
export interface Proof {
  present(challenge: Challenge): Promise<Credentials>
  remember(auth: z.infer<typeof accepted>): void
}

export function parseInvitation(
  text: string,
  name: string,
  known: readonly Computer[] = [],
): { host: Computer; proof: Proof } {
  try {
    if (!name.trim() || name.trim().length > 64 || text.length > 2048) throw new Failure('invalid')
    const parsed = invitation.parse(JSON.parse(text))
    const host = computer.parse({ ...parsed, lastSeen: Date.now() })
    if (known.some((item) => item.serverId === host.serverId && item.publicKey !== host.publicKey))
      throw new Failure('keyChanged')
    let credentials: Credentials = { kind: 'pair', code: parsed.code, name: name.trim() }
    let expires = Date.now() + 300_000
    return {
      host,
      proof: {
        async present() {
          if (expires <= Date.now()) throw new Failure('invalid')
          return credentials
        },
        remember(auth) {
          if (auth.token) credentials = { kind: 'token', id: auth.id, token: auth.token }
          if (credentials.kind !== 'token' || credentials.id !== auth.id) throw new Failure('protocol')
          expires = auth.expires * 1000
        },
      },
    }
  } catch (error) {
    if (error instanceof Failure) throw error
    throw new Failure('invalid')
  }
}

type Open = (url: string) => WebSocket
interface Arguments {
  host: Computer
  proof: Proof
  events: ConnectionEvents
  signal: AbortSignal
  open?: Open
}

function problem(status: number): Problem {
  switch (status) {
    case 400:
      return 'badRequest'
    case 403:
      return 'denied'
    case 404:
    case 409:
      return 'gone'
    case 413:
      return 'large'
    case 426:
      return 'unsupported'
    case 429:
      return 'busy'
    default:
      return 'failed'
  }
}

// After the caller times out, only the host's occupied place and its cleanup timer remain.
type Call = { resolve?: (v: unknown) => void; reject?: (e: Failure) => void; timer: ReturnType<typeof setTimeout> }
type Waiting = { start: () => void; reject: (e: Failure) => void; timer: ReturnType<typeof setTimeout> }
const REQUEST_TIMEOUT = 30_000
// The computer answers a ninth request in flight with 429. A baseline read (`/m1/state`, `/m1/info`) may take the last place;
// any other waits in this tab for a free one, so a slow flow or detail read never refuses the read that keeps the link.
const MAXIMUM_IN_FLIGHT = 8
const isBaseline = (method: string, path: string) => method === 'GET' && (path === '/m1/state' || path === '/m1/info')

// One socket, one handshake, no downgrade, offline queue or request replay.
export function openTunnel({
  host,
  proof,
  events,
  signal,
  open = (url) => new WebSocket(url),
}: Arguments): Promise<Pipe> {
  return new Promise((resolve, reject) => {
    if (signal.aborted) return reject(new Failure('offline'))
    const pair = generateKeyPair()
    const nonce = generateHandshakeNonce()
    const clientKey = toBase64(pair.publicKey)
    const params = new URLSearchParams({
      serverId: host.serverId,
      role: 'client',
      connectionId: crypto.randomUUID(),
      v: '1',
    })
    events.stage?.('relay')
    const ws = open(`${relay}/ws?${params}`)
    ws.binaryType = 'arraybuffer'
    let cipher: RelayCipher | undefined
    let device: string | undefined
    let online = false
    let ended = false
    let awaitingProof = false
    const pending = new Map<string, Call>()
    const urgent: Waiting[] = []
    const waiting: Waiting[] = []
    let deadline = setTimeout(() => finish('offline'), 20_000)
    let last = Date.now()
    let heartbeat: ReturnType<typeof setInterval> | undefined

    function abort() {
      finish('offline', false)
    }
    function finish(why: Problem, report = true) {
      if (ended) return
      ended = true
      clearTimeout(deadline)
      clearInterval(heartbeat)
      signal.removeEventListener('abort', abort)
      pair.secretKey.fill(0)
      cipher?.destroy()
      ws.onmessage = ws.onopen = ws.onerror = ws.onclose = null
      ws.close()
      const error = new Failure(why)
      for (const call of [...pending.values(), ...urgent.splice(0), ...waiting.splice(0)]) {
        clearTimeout(call.timer)
        call.reject?.(error)
      }
      pending.clear()
      if (!online) reject(error)
      else if (report) events.closed(error)
    }
    // Start the requests that wait, baseline reads first, as places free up.
    function pump() {
      for (;;) {
        if (ended) return
        const next =
          urgent.length && pending.size < MAXIMUM_IN_FLIGHT
            ? urgent.shift()
            : waiting.length && pending.size < MAXIMUM_IN_FLIGHT - 1
              ? waiting.shift()
              : undefined
        if (!next) return
        next.start()
      }
    }
    function send(value: unknown) {
      if (ended || !cipher || ws.readyState !== 1) throw new Failure('offline')
      const plain = new TextEncoder().encode(JSON.stringify(value))
      // Do not consume a sequence number for an unsent frame.
      if (plain.length + NONCE_LENGTH + TAG_LENGTH > MAXIMUM_FRAME) throw new Failure('large')
      ws.send(new Uint8Array(cipher.seal(plain)))
    }
    const pipe: Pipe = {
      get device() {
        return device
      },
      close: abort,
      request(method, path, body) {
        return new Promise((resolve, reject) => {
          if (ended || !online) return reject(new Failure('offline'))
          const id = crypto.randomUUID()
          const baseline = isBaseline(method, path)
          const queue = baseline ? urgent : waiting
          let queued: Waiting | undefined
          // One deadline from the call: time spent waiting for a place counts.
          const timer = setTimeout(() => {
            if (queued) {
              queue.splice(queue.indexOf(queued), 1)
              // Never sent: the computer did not see it, so it is refused like the computer's own 429.
              reject(new Failure('busy', 429))
              return
            }
            // The host still counts this ID. A late reply frees it normally. If it never arrives,
            // end the tunnel after another deadline instead of reusing a place that may still be busy.
            pending.set(id, { timer: setTimeout(() => finish('offline'), REQUEST_TIMEOUT) })
            reject(new Failure('slow'))
          }, REQUEST_TIMEOUT)
          const start = () => {
            queued = undefined
            pending.set(id, { resolve, reject, timer })
            try {
              send({ id, method, path, body })
            } catch (error) {
              if (error instanceof Failure && error.reason === 'large') {
                clearTimeout(timer)
                pending.delete(id)
                reject(new Failure('large', 413))
                pump()
                return
              }
              finish('offline')
            }
          }
          if (pending.size < MAXIMUM_IN_FLIGHT - (baseline ? 0 : 1) && !queue.length) start()
          else queue.push((queued = { start, reject, timer }))
        })
      },
      hidden(hidden) {
        // A typed frame: a computer that does not know it ignores it (relay/connection.rs).
        if (online && !ended) {
          try {
            send({ type: 'visibility', hidden })
          } catch {
            /* The socket's own error ends the link. */
          }
        }
      },
    }

    async function receive(frame: unknown) {
      if (ended) return
      if (!cipher) {
        if (typeof frame !== 'string' || frame.length > 4096) throw new Failure('protocol')
        const parsed = ready.safeParse(JSON.parse(frame))
        if (!parsed.success) throw new Failure('unsupported')
        const remote = parsed.data
        if (remote.serverKey !== host.publicKey) throw new Failure('keyChanged')
        const key = deriveForwardSecretSessionKey({
          clientSecretKey: pair.secretKey,
          clientPublicKey: pair.publicKey,
          hostStaticPublicKey: fromBase64(remote.serverKey),
          hostEphemeralPublicKey: fromBase64(remote.ephemeralKey),
          clientNonce: nonce,
          serverNonce: fromBase64(remote.nonce),
        })
        pair.secretKey.fill(0)
        cipher = new RelayCipher(key, DIRECTION_CLIENT_TO_HOST, DIRECTION_HOST_TO_CLIENT, true)
        awaitingProof = true
        events.stage?.('approval')
        const credentials = await proof.present({ nonce: remote.nonce, clientKey })
        if (ended) return
        awaitingProof = false
        send({ type: 'auth', role: 'web', credentials })
        return
      }
      if (frame instanceof ArrayBuffer && frame.byteLength > MAXIMUM_FRAME) throw new Failure('large')
      if (awaitingProof || !(frame instanceof ArrayBuffer)) throw new Failure('protocol')
      const value = z.record(z.string(), z.unknown()).parse(cipher.openJson(new Uint8Array(frame)))
      last = Date.now()
      if (!online) {
        if (value.type === 'auth_pending') {
          events.pending(value.phone === true)
          clearTimeout(deadline)
          deadline = setTimeout(() => finish('timeout'), 65_000)
          return
        }
        if (value.type === 'auth_error') {
          const result = denial.safeParse(value.reason)
          throw new Failure(result.success ? result.data : 'denied')
        }
        const auth = accepted.parse(value)
        if (auth.expires * 1000 <= last) throw new Failure('revoked')
        proof.remember(auth)
        device = auth.id
        clearTimeout(deadline)
        deadline = setTimeout(() => finish('revoked'), Math.min(43_200_000, auth.expires * 1000 - last))
        online = true
        heartbeat = setInterval(() => {
          if (Date.now() - last > 60_000) return finish('offline')
          try {
            send({ type: 'ping' })
          } catch {
            finish('offline')
          }
        }, 20_000)
        resolve(pipe)
        return
      }
      if (value.type === 'ping') return send({ type: 'pong' })
      if (value.type === 'pong') return
      if (value.type === 'notify') return events.notify(notice.parse(value))
      if (value.type === 'revoked') return finish('revoked')
      const response = reply.parse(value)
      const call = pending.get(response.id)
      if (!call) return
      pending.delete(response.id)
      clearTimeout(call.timer)
      if (response.status >= 200 && response.status < 300) call.resolve?.(response.body)
      else call.reject?.(new Failure(problem(response.status), response.status))
      pump()
    }

    signal.addEventListener('abort', abort, { once: true })
    ws.onopen = () => {
      events.stage?.('handshake')
      try {
        ws.send(JSON.stringify({ type: 'hello', v: 1, fs: 1, web: 1, clientKey, nonce: toBase64(nonce) }))
      } catch {
        finish('offline')
      }
    }
    ws.onmessage = (event) => {
      void receive(event.data).catch((error) => finish(error instanceof Failure ? error.reason : 'protocol'))
    }
    ws.onerror = () => finish('offline')
    ws.onclose = (event) => finish(event.code === 4429 ? 'busy' : 'offline')
  })
}
