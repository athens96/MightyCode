import { generateKeyPairSync, createHash, randomBytes, sign } from 'node:crypto'
import { isoCBOR } from '@simplewebauthn/server/helpers'
import { z } from 'zod'

export function signingPair() {
  const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' })
  const { x, y } = publicKey.export({ format: 'jwk' })
  if (!x || !y) throw new Error('missing coordinates')
  const point = Buffer.concat([Buffer.of(4), Buffer.from(x, 'base64url'), Buffer.from(y, 'base64url')])
  return { privateKey, publicKey, point }
}
const hash = (data: Buffer | string) => createHash('sha256').update(data).digest()
const registration = z.object({
  challenge: z.string(),
  user: z.object({ id: z.string() }),
  rp: z.object({ id: z.string() }),
})
const challenge = z.object({ challenge: z.string() })
// A software authenticator for local fixtures, with actual CBOR attestation and P-256 signatures.
export function authenticator(origin: string) {
  const { privateKey, point } = signingPair()
  const cose = isoCBOR.encode(
    new Map<number, number | Uint8Array>([
      [1, 2],
      [3, -7],
      [-1, 1],
      [-2, point.subarray(1, 33)],
      [-3, point.subarray(33)],
    ]),
  )
  const raw = randomBytes(32)
  const id = raw.toString('base64url')
  const base = { id, rawId: id, type: 'public-key' as const, clientExtensionResults: {} }
  let account = ''
  const rp = hash(new URL(origin).hostname)
  const client = (challenge: string, type: string) =>
    Buffer.from(JSON.stringify({ type, origin, challenge, crossOrigin: false }))
  return {
    register(options: unknown) {
      const value = registration.parse(options)
      account = value.user.id
      const authData = Buffer.concat([
        hash(value.rp.id),
        Buffer.of(0x45),
        Buffer.alloc(20),
        Buffer.of(0, raw.length),
        raw,
        cose,
      ])
      const attestation = isoCBOR.encode(
        new Map<string, string | Uint8Array | Map<string, string>>([
          ['fmt', 'none'],
          ['attStmt', new Map<string, string>()],
          ['authData', authData],
        ]),
      )
      return {
        ...base,
        response: {
          clientDataJSON: client(value.challenge, 'webauthn.create').toString('base64url'),
          attestationObject: Buffer.from(attestation).toString('base64url'),
        },
      }
    },
    login(options: unknown, counter = 1) {
      const data = client(challenge.parse(options).challenge, 'webauthn.get')
      const authData = Buffer.concat([rp, Buffer.of(5, 0, 0, 0, counter)])
      const signature = sign('sha256', Buffer.concat([authData, hash(data)]), privateKey)
      return {
        ...base,
        response: {
          clientDataJSON: data.toString('base64url'),
          authenticatorData: authData.toString('base64url'),
          signature: signature.toString('base64url'),
          userHandle: account,
        },
      }
    },
  }
}
