import { createPublicKey, randomBytes, sign, verify, type KeyObject } from 'node:crypto'
import { z } from 'zod'
import { certificateLife, digest, id, label, minute, random, Refusal, serverId, type Session, Store } from './store.ts'

export const host = z.strictObject({
  serverId,
  publicKey: z.string().regex(/^[A-Za-z0-9+/]{43}=$/),
  name: label,
  platform: z.enum(['win32', 'darwin']),
})
export const linkCode = z.string().regex(/^[0-9A-F]{12}$/)
export const browser = z.strictObject({
  name: label,
  key: z.string().regex(/^B[A-Za-z0-9_-]{86}$/),
  signature: z.string().regex(/^[A-Za-z0-9_-]{86}$/),
})
const hostColumns = 'serverId, name, platform, publicKey'
function withFingerprint(row: Record<string, unknown>) {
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
  constructor(store: Store, key: KeyObject) {
    this.store = store
    this.signingKey = key
    this.issuer = publicPoint(key)
  }
  // A host proves possession of a separate secret derived locally. Its relay token is never used here.
  begin(body: unknown, secretHash: string) {
    const machine = host.parse(body)
    const db = this.store
    const current = db.one('SELECT 1 FROM hosts WHERE serverId=?', machine.serverId)
    if (current) throw new Refusal(409)
    const code = randomBytes(6).toString('hex').toUpperCase(),
      attempt = random()
    db.run(
      'INSERT INTO linking VALUES(?,?,?,?,?,?,?,?,NULL)',
      digest(code),
      attempt,
      machine.serverId,
      machine.name,
      machine.platform,
      machine.publicKey,
      secretHash,
      db.now() + 5 * minute,
    )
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
  confirm(session: Session, code: string, expected: string) {
    const db = this.store
    db.transaction(() => {
      const hash = digest(code)
      if (this.inspect(code).fingerprint !== expected) throw new Refusal(409)
      if (
        !db.run(
          `UPDATE linking SET account=? WHERE codeHash=? AND expires>? AND account IS NULL`,
          session.account,
          hash,
          db.now(),
        )
      )
        throw new Refusal(409)
      db.log(session.account, 'confirm-computer')
    })
  }
  poll(attempt: string, secretHash: string) {
    const db = this.store
    return db.transaction(() => {
      const row = db.one(
        'SELECT account,serverId FROM linking WHERE attempt=? AND secretHash=? AND expires>?',
        attempt,
        secretHash,
        db.now(),
      )
      if (!row) throw new Refusal(404)
      if (!row.account) return { pending: true }
      if (
        !db.run(
          `INSERT OR IGNORE INTO hosts(serverId,account,name,platform,publicKey,secretHash,lastSeen)
        SELECT serverId,account,name,platform,publicKey,secretHash,? FROM linking WHERE attempt=?`,
          db.now() * 1000,
          attempt,
        )
      )
        throw new Refusal(409)
      // Only one link can win. Retire overlapping codes so they cannot survive an unlink.
      db.run('DELETE FROM linking WHERE serverId=?', serverId.parse(row.serverId))
      // Relinking must not leave a window in which a revoked certificate can ask for approval.
      return { pending: false, ...this.trust(id.parse(row.account)) }
    })
  }
  sync(machine: string, secretHash: string, unlink: boolean) {
    const db = this.store
    const row = db.one('SELECT account FROM hosts WHERE serverId=? AND secretHash=?', machine, secretHash)
    if (!row) throw new Refusal()
    const account = id.parse(row.account)
    if (unlink) {
      db.run('DELETE FROM hosts WHERE serverId=?', machine)
      db.log(account, 'unlink')
      return { ok: true }
    }
    db.run('UPDATE hosts SET lastSeen=? WHERE serverId=?', db.now() * 1000, machine)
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
