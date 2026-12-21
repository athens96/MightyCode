import { z } from 'zod'
import { Failure, type Computer } from './protocol'

// Base64 as the relay crypto (mobile/src/api/relay/crypto.ts) writes keys and digests, so the first page does not load that
// module and its ciphers (MC-514). `fromBase64` reads the padded standard alphabet a computer's key comes in.
export const toBase64Url = (bytes: Uint8Array) =>
  btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '')
export const fromBase64 = (text: string) => Uint8Array.from(atob(text), (char) => char.charCodeAt(0))

// Only non-exportable browser keys and the first public key seen for each host are durable.
async function cache() {
  return new Promise<IDBDatabase>((resolve, reject) => {
    const db = indexedDB.open('mighty-web-identity', 1)
    db.onupgradeneeded = () => db.result.createObjectStore('identity')
    db.onsuccess = () => resolve(db.result)
    db.onerror = () => reject(new Failure('storage'))
  })
}

export async function exclusive<T>(key: string, fn: () => Promise<T>) {
  if (!navigator.locks) throw new Failure('storage')
  return navigator.locks.request('mighty-web-' + key, fn)
}

async function record(id: string, value?: unknown): Promise<unknown> {
  const db = await cache()
  try {
    return await new Promise<unknown>((resolve, reject) => {
      const transaction = db.transaction('identity', value === undefined ? 'readonly' : 'readwrite')
      const entries = transaction.objectStore('identity')
      const request = value === undefined ? entries.get(id) : entries.put(value, id)
      transaction.oncomplete = () => resolve(request.result)
      transaction.onabort = () => reject(new Failure('storage'))
    })
  } finally {
    db.close()
  }
}

export async function digest(bytes: Uint8Array) {
  return toBase64Url(new Uint8Array(await crypto.subtle.digest('SHA-256', new Uint8Array(bytes))))
}

export async function pin(
  account: string,
  host: Pick<Computer, 'publicKey' | 'serverId'>,
  fingerprint: string,
  confirmed = false,
) {
  if ((await digest(fromBase64(host.publicKey))) !== fingerprint) throw new Failure('keyChanged')
  const id = account + '-' + host.serverId
  await exclusive(id, async () => {
    const old = await record(id)
    if (old && old !== host.publicKey && !confirmed) throw new Failure('keyChanged')
    if (!old || confirmed) await record(id, host.publicKey)
  })
}

export function identity(account: string, registered: string | null, activeDevices: string[]) {
  return exclusive(account, async () => {
    const id = 'device-' + account
    const keys = z.object({
      publicKey: z.instanceof(CryptoKey),
      privateKey: z
        .instanceof(CryptoKey)
        .refine((k) => k.type === 'private' && !k.extractable && k.algorithm.name === 'ECDSA'),
    })

    const cached = await record(id)
    let pair = cached ? keys.parse(cached) : undefined
    if (registered && !pair) throw new Failure('signInAgain')
    async function encode(key: CryptoKey) {
      const bytes = new Uint8Array(await crypto.subtle.exportKey('raw', key))
      return { point: toBase64Url(bytes), device: await digest(bytes) }
    }
    // Only a fresh passkey session can register a replacement after recovery/revocation.
    if (!pair || (!registered && !activeDevices.includes((await encode(pair.publicKey)).device))) {
      pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify'])
      await record(id, pair)
    }
    const { point, device } = await encode(pair.publicKey)
    if (registered && registered !== device) throw new Failure('signInAgain')
    const key = pair.privateKey
    return {
      point,
      device,
      async sign(text: string) {
        const signature = await crypto.subtle.sign(
          { name: 'ECDSA', hash: 'SHA-256' },
          key,
          new TextEncoder().encode(text),
        )
        return toBase64Url(new Uint8Array(signature))
      },
    }
  })
}
