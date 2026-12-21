import { diffieHellman, generateKeyPairSync, randomBytes, type KeyObject } from 'node:crypto'
import { hostProof, x25519Key, type Devices } from '../src/devices.ts'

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
  const shared = diffieHellman({ privateKey, publicKey: x25519Key(Buffer.from(challenge.key, 'base64url')) })
  const proof = hostProof(shared, origin, machine.serverId, machine.publicKey, secretHash, challenge.nonce)
  return { ...machine, nonce: challenge.nonce, proof }
}

/** `begin` through the service object, with the proof a genuine host makes. */
export function begin(
  devices: Devices,
  host: { machine: { serverId: string; publicKey: string }; privateKey: KeyObject },
  secretHash: string,
  { client = null, short = false }: { client?: string | null; short?: boolean } = {},
) {
  const challenge = devices.challenge(secretHash)
  const body = answer(devices.origin, host.machine, host.privateKey, secretHash, challenge)
  return devices.begin(short ? { ...body, short: true } : body, secretHash, client)
}
