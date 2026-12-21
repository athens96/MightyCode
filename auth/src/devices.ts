import {
  createHmac,
  createPublicKey,
  diffieHellman,
  generateKeyPairSync,
  hkdfSync,
  randomBytes,
  sign,
  timingSafeEqual,
  verify,
  type KeyObject,
} from 'node:crypto'
import { z } from 'zod'
import { certificateLife, digest, id, label, minute, random, Refusal, serverId, type Session, Store } from './store.ts'

export const host = z.strictObject({
  serverId,
  publicKey: z.string().regex(/^[A-Za-z0-9+/]{43}=$/),
  name: label,
  platform: z.enum(['win32', 'darwin']),
  nonce: z.string().regex(/^[0-9]{10}\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}$/),
  proof: z.string().regex(/^[A-Za-z0-9_-]{43}$/),
  // MC-510: an app that shows an 8-character code asks for one. Older apps take only 12 hex digits.
  short: z.literal(true).optional(),
})
const challengeLife = 2 * minute
const x25519Spki = Buffer.from('302a300506032b656e032100', 'hex')
export function x25519Key(raw: Buffer) {
  if (raw.length !== 32) throw new Refusal(403)
  return createPublicKey({ key: Buffer.concat([x25519Spki, raw]), format: 'der', type: 'spki' })
}
/**
 * What a host sends to show it holds the X25519 key it lists (MC-469): HKDF-SHA256 over the shared secret of its key
 * and the challenge key, bound to the service, the computer, its bearer and the nonce. See docs/web-client.md.
 */
export function hostProof(
  shared: Buffer,
  origin: string,
  machine: string,
  publicKey: string,
  secretHash: string,
  nonce: string,
) {
  const info = ['mighty-account-host-proof-v1', origin, machine, publicKey, secretHash, nonce].join('\n')
  return Buffer.from(hkdfSync('sha256', shared, Buffer.alloc(0), info, 32)).toString('base64url')
}
/** A code in its canonical form: 12 hex digits (0.8.9 apps) or 8 Crockford base32 characters (MC-510), no dash. */
export const linkCode = z.string().regex(/^(?:[0-9A-F]{12}|[0-9A-HJKMNP-TV-Z]{8})$/)
const crockford = '0123456789ABCDEFGHJKMNPQRSTVWXYZ'
/** Eight Crockford base32 characters of 40 random bits, 5 bits each from the most significant (MC-510). */
export function shortCode(bytes = randomBytes(5)) {
  let value = 0n
  for (const byte of bytes.subarray(0, 5)) value = (value << 8n) | BigInt(byte)
  let code = ''
  for (let i = 0; i < 8; i++) code += crockford[Number((value >> BigInt(35 - 5 * i)) & 31n)]
  return code
}
export const browser = z.strictObject({
  name: label,
  key: z.string().regex(/^B[A-Za-z0-9_-]{86}$/),
  signature: z.string().regex(/^[A-Za-z0-9_-]{86}$/),
})
const hostColumns = 'serverId, name, platform, publicKey'
function withFingerprint<T extends Record<string, unknown>>(row: T) {
  return { ...row, fingerprint: digest(Buffer.from(z.string().parse(row.publicKey), 'base64')) }
}
function publicPoint(privateKey: KeyObject) {
  const { x, y } = createPublicKey(privateKey).export({ format: 'jwk' })
  if (!x || !y || privateKey.asymmetricKeyDetails?.namedCurve !== 'prime256v1')
    throw new Error('A P-256 signing key is required')
  return Buffer.concat([Buffer.of(4), Buffer.from(x, 'base64url'), Buffer.from(y, 'base64url')]).toString('base64url')
}

export class Devices {
  readonly store: Store
  private signingKey: KeyObject
  readonly issuer: string
  readonly origin: string
  // Challenges are stateless: a key pair and a nonce key that live as long as the process.
  private exchange = generateKeyPairSync('x25519')
  private nonceKey = randomBytes(32)
  readonly exchangeKey: string
  constructor(store: Store, key: KeyObject, origin: string) {
    this.store = store
    this.signingKey = key
    this.issuer = publicPoint(key)
    this.origin = origin
    const x = this.exchange.publicKey.export({ format: 'jwk' }).x
    if (!x) throw new Error('An X25519 key is required')
    this.exchangeKey = x
  }
  private nonceMac(nonce: string, secretHash: string) {
    return createHmac('sha256', this.nonceKey).update(nonce + '.' + secretHash).digest('base64url')
  }
  // A nonce is good for two minutes and only with the bearer that asked for it.
  challenge(secretHash: string) {
    const nonce = `${this.store.now() + challengeLife}.${random(16)}`
    return { nonce: nonce + '.' + this.nonceMac(nonce, secretHash), key: this.exchangeKey }
  }
  /*
   * The serverId is the hash of the relay token, which never leaves the computer for this service, so it cannot be
   * proven here. The host proves instead that it holds the X25519 key it lists, and a serverId is no longer reserved
   * by whoever links it first: each account keeps its own entry, and only the entry whose account the computer itself
   * pinned is ever honoured by the computer (MC-469).
   */
  private prove(machine: z.infer<typeof host>, secretHash: string) {
    const [expires = '', rand = '', mac = ''] = machine.nonce.split('.')
    const now = this.store.now()
    const left = Number(expires) - now
    const expected = Buffer.from(this.nonceMac(expires + '.' + rand, secretHash))
    if (left <= 0 || left > challengeLife || !timingSafeEqual(expected, Buffer.from(mac))) throw new Refusal(403)
    let shared: Buffer
    try {
      shared = diffieHellman({
        privateKey: this.exchange.privateKey,
        publicKey: x25519Key(Buffer.from(machine.publicKey, 'base64')),
      })
    } catch {
      throw new Refusal(403)
    }
    if (shared.every((byte) => byte === 0)) throw new Refusal(403)
    const proof = hostProof(shared, this.origin, machine.serverId, machine.publicKey, secretHash, machine.nonce)
    if (!timingSafeEqual(Buffer.from(proof), Buffer.from(machine.proof))) throw new Refusal(403)
  }
  // A host proves possession of a separate secret derived locally and of its X25519 key.
  // Its relay token is never used here. `client` is the network client that asked (MC-510): only a browser signed in
  // from the same client sees this computer in `link/nearby` and may claim it without the code.
  begin(body: unknown, secretHash: string, client: string | null = null) {
    // 0.8.6-0.8.8 hosts send no proof. They need a newer app.
    if (body && typeof body === 'object' && !('proof' in body)) throw new Refusal(426)
    const machine = host.parse(body)
    this.prove(machine, secretHash)
    const db = this.store
    const code = machine.short ? shortCode() : randomBytes(6).toString('hex').toUpperCase(),
      attempt = random(),
      ticket = random()
    db.transaction(() => {
      // The newest code of a computer replaces its earlier ones.
      db.run('DELETE FROM linking WHERE serverId=? AND secretHash=?', machine.serverId, secretHash)
      db.run(
        `INSERT INTO linking(codeHash,attempt,serverId,name,platform,publicKey,secretHash,expires,account,client,ticket)
        VALUES(?,?,?,?,?,?,?,?,NULL,?,?)`,
        digest(code),
        attempt,
        machine.serverId,
        machine.name,
        machine.platform,
        machine.publicKey,
        secretHash,
        db.now() + 5 * minute,
        client,
        ticket,
      )
    })
    return { code, attempt, issuer: this.issuer }
  }
  inspect(code: string) {
    const row = this.store.one(
      `SELECT ${hostColumns} FROM linking WHERE codeHash=? AND expires>? AND account IS NULL`,
      digest(code),
      this.store.now(),
    )
    if (!row) throw new Refusal(404)
    return withFingerprint(row)
  }
  private refuseOtherKey(account: string, machine: string, publicKey: string) {
    const current = this.store.one('SELECT publicKey FROM hosts WHERE account=? AND serverId=?', account, machine)
    if (current && current.publicKey !== publicKey) throw new Refusal(409)
  }
  confirm(session: Session, code: string, expected: string) {
    this.settle(session, expected, 'codeHash=?', digest(code))
  }
  /**
   * The computers that began linking from the network client this browser asks from and nobody has taken yet,
   * newest first (MC-510). `expires` is in Unix seconds, like `now`.
   */
  nearby(client: string) {
    const now = this.store.now()
    const computers = this.store
      .all(
        `SELECT ticket,name,platform,publicKey,expires FROM linking
        WHERE client=? AND ticket IS NOT NULL AND account IS NULL AND expires>? ORDER BY expires DESC, rowid DESC LIMIT 3`,
        client,
        now,
      )
      .map((row) => {
        const { publicKey: _, ...rest } = withFingerprint(row)
        return rest
      })
    return { now, computers }
  }
  /** Takes a computer from `nearby` for this account: only from the client that began it, with its fingerprint. */
  claim(session: Session, ticket: string, expected: string, client: string) {
    return this.settle(session, expected, 'ticket=? AND client=?', ticket, client)
  }
  private settle(session: Session, expected: string, where: string, ...keys: string[]) {
    const db = this.store
    return db.transaction(() => {
      const row = db.one(
        `SELECT ${hostColumns} FROM linking WHERE ${where} AND expires>? AND account IS NULL`,
        ...keys,
        db.now(),
      )
      if (!row) throw new Refusal(404)
      const pending = withFingerprint(row)
      if (pending.fingerprint !== expected) throw new Refusal(409)
      // A code for a computer this account already has, under another key, is someone else's (MC-469).
      this.refuseOtherKey(session.account, z.string().parse(pending.serverId), z.string().parse(pending.publicKey))
      if (
        !db.run(
          `UPDATE linking SET account=? WHERE ${where} AND expires>? AND account IS NULL`,
          session.account,
          ...keys,
          db.now(),
        )
      )
        throw new Refusal(409)
      db.log(session.account, 'confirm-computer')
      return pending
    })
  }
  poll(attempt: string, secretHash: string) {
    const db = this.store
    return db.transaction(() => {
      const row = db.one(
        'SELECT account,serverId,publicKey FROM linking WHERE attempt=? AND secretHash=? AND expires>?',
        attempt,
        secretHash,
        db.now(),
      )
      if (!row) throw new Refusal(404)
      if (!row.account) return { pending: true }
      const machine = serverId.parse(row.serverId),
        account = id.parse(row.account)
      // The account may have linked the real computer since the code was confirmed.
      this.refuseOtherKey(account, machine, z.string().parse(row.publicKey))
      // The same computer (its secret) replaces a link it lost track of, say an unlink whose reply never came,
      // and an account keeps one entry per computer.
      for (const old of db.all(
        'SELECT account FROM hosts WHERE serverId=? AND secretHash=? AND account<>?',
        machine,
        secretHash,
        account,
      ))
        db.log(id.parse(old.account), 'unlink')
      db.run('DELETE FROM hosts WHERE serverId=? AND (secretHash=? OR account=?)', machine, secretHash, account)
      db.run(
        `INSERT INTO hosts(serverId,account,name,platform,publicKey,secretHash,lastSeen)
        SELECT serverId,account,name,platform,publicKey,secretHash,? FROM linking WHERE attempt=?`,
        db.now() * 1000,
        attempt,
      )
      // Retire this computer's other codes so they cannot survive an unlink.
      db.run('DELETE FROM linking WHERE serverId=? AND secretHash=?', machine, secretHash)
      // Relinking must not leave a window in which a revoked certificate can ask for approval.
      return { pending: false, ...this.trust(account) }
    })
  }
  sync(machine: string, secretHash: string, unlink: boolean) {
    const db = this.store
    const row = db.one('SELECT account FROM hosts WHERE serverId=? AND secretHash=?', machine, secretHash)
    if (!row) throw new Refusal()
    const account = id.parse(row.account)
    if (unlink) {
      db.run('DELETE FROM hosts WHERE serverId=? AND secretHash=?', machine, secretHash)
      db.run('DELETE FROM linking WHERE serverId=? AND secretHash=?', machine, secretHash)
      db.log(account, 'unlink')
      return { ok: true }
    }
    db.run('UPDATE hosts SET lastSeen=? WHERE serverId=? AND secretHash=?', db.now() * 1000, machine, secretHash)
    return this.trust(account)
  }
  private trust(account: string) {
    const db = this.store
    const since = db.now() - certificateLife
    const devices = db.all('SELECT id FROM devices WHERE account=? AND revoked IS NOT NULL', account).map((d) => d.id)
    const sessions = db
      .all('SELECT family FROM sessions WHERE account=? AND revoked>?', account, since)
      .map((d) => d.family)
    return { account, issuer: this.issuer, devices, sessions }
  }
  profile(session: Session) {
    const account = session.account
    return {
      account,
      device: session.device,
      challenge: digest('mighty-device-v1.' + session.family),
      computers: this.store
        .all(`SELECT ${hostColumns},lastSeen FROM hosts WHERE account=? ORDER BY lastSeen DESC`, account)
        .map(withFingerprint),
      devices: this.store.all(
        'SELECT id,name,seen FROM devices WHERE account=? AND revoked IS NULL ORDER BY seen DESC',
        account,
      ),
    }
  }
  register(session: Session, body: unknown) {
    const { key, name, signature } = browser.parse(body)
    const raw = Buffer.from(key, 'base64url')
    if (raw[0] !== 4 || raw.toString('base64url') !== key) throw new Refusal(400)
    const device = digest(raw)
    const db = this.store
    if (session.device && session.device !== device) throw new Refusal(409)
    const challenge = digest('mighty-device-v1.' + session.family)
    try {
      const point = createPublicKey({
        format: 'jwk',
        key: {
          kty: 'EC',
          crv: 'P-256',
          x: raw.subarray(1, 33).toString('base64url'),
          y: raw.subarray(33).toString('base64url'),
        },
      })
      if (
        !verify(
          'sha256',
          Buffer.from(challenge),
          { key: point, dsaEncoding: 'ieee-p1363' },
          Buffer.from(signature, 'base64url'),
        )
      )
        throw new Refusal()
    } catch {
      throw new Refusal(403)
    }
    db.transaction(() => {
      if (
        !db.run(
          `INSERT INTO devices VALUES(?,?,?,?,?,NULL)
        ON CONFLICT(account,id) DO UPDATE SET seen=excluded.seen WHERE revoked IS NULL`,
          session.account,
          device,
          name,
          key,
          db.now() * 1000,
        )
      )
        throw new Refusal(403)
      db.run('UPDATE sessions SET device=? WHERE family=?', device, session.family)
      if (!session.device) db.log(session.account, 'browser')
    })
    return { id: device }
  }
  certificate(session: Session, machine: string) {
    const db = this.store
    if (!session.device || !db.one('SELECT 1 FROM hosts WHERE serverId=? AND account=?', machine, session.account))
      throw new Refusal(404)
    const row = db.one(
      'SELECT key FROM devices WHERE account=? AND id=? AND revoked IS NULL',
      session.account,
      session.device,
    )
    if (!row) throw new Refusal(403)
    const iat = db.now()
    const exp = Math.min(iat + certificateLife, session.expires)
    const claims = {
      v: 1,
      account: session.account,
      device: session.device,
      session: session.family,
      serverId: machine,
      key: row.key,
      iat,
      exp,
    }
    const payload = Buffer.from(JSON.stringify(claims)).toString('base64url')
    const signature = sign('sha256', Buffer.from('mighty-web-cert-v1.' + payload), {
      key: this.signingKey,
      dsaEncoding: 'ieee-p1363',
    }).toString('base64url')
    return { certificate: payload + '.' + signature, expires: exp }
  }
}
