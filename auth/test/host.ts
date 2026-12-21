import { createPublicKey, diffieHellman, hkdfSync, generateKeyPairSync, randomBytes, type KeyObject } from 'node:crypto'

/** A computer with a real X25519 key, as the Rust host has one. */
export function computer(name = 'Computer', platform = 'darwin') {
  const { privateKey, publicKey } = generateKeyPairSync('x25519')
  const raw = Buffer.from(publicKey.export({ format: 'jwk' }).x ?? '', 'base64url')
  const machine = { serverId: randomBytes(32).toString('hex'), publicKey: raw.toString('base64'), name, platform }
  return { machine, privateKey }
}

/** What the host sends to `host/begin` after `host/challenge` answered `{ nonce, key }`. */
export function answer(
  origin: string,
  machine: { serverId: string; publicKey: string },
  privateKey: KeyObject,
  secretHash: string,
  challenge: { nonce: string; key: string },
) {
  const publicKey = createPublicKey({ key: { kty: 'OKP', crv: 'X25519', x: challenge.key }, format: 'jwk' })
  const shared = diffieHellman({ privateKey, publicKey })
  const info = ['mighty-account-host-proof-v1', origin, machine.serverId, machine.publicKey, secretHash, challenge.nonce]
  const proof = Buffer.from(hkdfSync('sha256', shared, Buffer.alloc(0), info.join('\n'), 32)).toString('base64url')
  return { ...machine, nonce: challenge.nonce, proof }
}
