import { DatabaseSync, type SQLInputValue } from 'node:sqlite'
import { createHash, randomBytes } from 'node:crypto'
import { z } from 'zod'

export const minute = 60,
  day = 86400,
  accessLife = 15 * minute,
  refreshLife = 30 * day,
  certificateLife = day / 2
export const random = (size = 32) => randomBytes(size).toString('base64url')
export const digest = (value: string | Buffer) => createHash('sha256').update(value).digest('base64url')
export class Refusal extends Error {
  readonly status: number
  constructor(status = 401) {
    super('request refused')
    this.status = status
  }
}
export const id = z.string().regex(/^[A-Za-z0-9_-]{43}$/)
export const serverId = z.string().regex(/^[0-9a-f]{64}$/)
export const label = z
  .string()
  .trim()
  .min(1)
  .max(64)
  .regex(/^[^\p{Cc}\p{Cf}]+$/u)
export const session = z.object({
  account: id,
  family: id,
  device: id.nullable(),
  fresh: z.number(),
  expires: z.number(),
})
export type Session = z.infer<typeof session>

// A serverId is not reserved by the first account that links it (MC-469): one entry per account and computer secret.
const hostTable = `
 serverId TEXT NOT NULL, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
 name TEXT NOT NULL, platform TEXT NOT NULL, publicKey TEXT NOT NULL, secretHash TEXT NOT NULL,
 lastSeen INTEGER NOT NULL, PRIMARY KEY(account,serverId), UNIQUE(serverId,secretHash)`
const schema = `
PRAGMA foreign_keys=ON;
PRAGMA journal_mode=WAL;
PRAGMA secure_delete=ON;
PRAGMA busy_timeout=3000;
CREATE TABLE IF NOT EXISTS accounts(
 id TEXT PRIMARY KEY, recovery TEXT UNIQUE NOT NULL,
 passkey TEXT UNIQUE NOT NULL, publicKey TEXT NOT NULL, counter INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS devices(
 account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE, id TEXT NOT NULL,
 name TEXT NOT NULL, key TEXT NOT NULL, seen INTEGER NOT NULL, revoked INTEGER,
 PRIMARY KEY(account,id)
) STRICT;
CREATE TABLE IF NOT EXISTS sessions(
 family TEXT PRIMARY KEY, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
 device TEXT, accessHash TEXT UNIQUE NOT NULL, accessEnd INTEGER NOT NULL,
 refreshHash TEXT UNIQUE NOT NULL, expires INTEGER NOT NULL, fresh INTEGER NOT NULL, revoked INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS account_sessions ON sessions(account);
CREATE TABLE IF NOT EXISTS consumed(
 hash TEXT PRIMARY KEY, family TEXT NOT NULL REFERENCES sessions(family) ON DELETE CASCADE
) STRICT;
CREATE TABLE IF NOT EXISTS hosts(${hostTable}) STRICT;
CREATE TABLE IF NOT EXISTS linking(
 codeHash TEXT PRIMARY KEY, attempt TEXT UNIQUE NOT NULL, serverId TEXT NOT NULL,
 name TEXT NOT NULL, platform TEXT NOT NULL, publicKey TEXT NOT NULL, secretHash TEXT NOT NULL,
 expires INTEGER NOT NULL, account TEXT REFERENCES accounts(id) ON DELETE CASCADE,
 client TEXT, ticket TEXT
) STRICT;
-- Google sign-in, approval and admin (MC-509). Accounts made before it have no row here and count as active.
CREATE TABLE IF NOT EXISTS members(
 account TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE, sub TEXT UNIQUE, email TEXT, name TEXT,
 status TEXT NOT NULL CHECK(status IN ('active','pending','blocked')), created INTEGER, seen INTEGER
) STRICT;
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS audit(
 account TEXT REFERENCES accounts(id) ON DELETE CASCADE, event TEXT NOT NULL, at INTEGER NOT NULL
) STRICT;
`

export const statuses = ['active', 'pending', 'blocked'] as const
export type Status = (typeof statuses)[number]
export const signupModes = ['open', 'approval', 'closed'] as const
export type SignupMode = (typeof signupModes)[number]

export class Store {
  readonly db: DatabaseSync
  readonly now: () => number
  constructor(file: string, now = () => Math.floor(Date.now() / 1000)) {
    this.db = new DatabaseSync(file)
    this.db.exec(schema)
    this.now = now
    // Databases made before 0.8.9 keyed hosts by serverId alone.
    if (!this.all('PRAGMA table_info(hosts)').some((column) => column.name === 'account' && column.pk))
      this.db.exec(`BEGIN IMMEDIATE;
        CREATE TABLE hosts_v2(${hostTable}) STRICT;
        INSERT INTO hosts_v2 SELECT serverId,account,name,platform,publicKey,secretHash,lastSeen FROM hosts;
        DROP TABLE hosts;
        ALTER TABLE hosts_v2 RENAME TO hosts;
        COMMIT;`)
    // Databases made before 0.8.10 have no client or ticket for a code (MC-510). SQLite adds no UNIQUE column.
    const linking = new Set(this.all('PRAGMA table_info(linking)').map((column) => column.name))
    for (const column of ['client', 'ticket'])
      if (!linking.has(column)) this.db.exec(`ALTER TABLE linking ADD COLUMN ${column} TEXT`)
    this.db.exec('CREATE UNIQUE INDEX IF NOT EXISTS linking_ticket ON linking(ticket)')
  }
  one(sql: string, ...params: SQLInputValue[]) {
    return this.db.prepare(sql).get(...params)
  }
  all(sql: string, ...params: SQLInputValue[]) {
    return this.db.prepare(sql).all(...params)
  }
  run(sql: string, ...params: SQLInputValue[]) {
    return this.db.prepare(sql).run(...params).changes
  }
  transaction<T>(fn: () => T) {
    this.db.exec('BEGIN IMMEDIATE')
    try {
      const result = fn()
      this.db.exec('COMMIT')
      return result
    } catch (error) {
      this.db.exec('ROLLBACK')
      throw error
    }
  }
  log(account: string | null, event: string) {
    this.run('INSERT INTO audit VALUES(?,?,?)', account, event, this.now())
  }
  prune() {
    const now = this.now()
    // A linked computer may begin again to replace a link it lost, so only expiry retires a code here.
    this.run('DELETE FROM linking WHERE expires<=?', now)
    this.run('DELETE FROM sessions WHERE expires<=? OR revoked<=?', now, now - certificateLife)
    this.run('DELETE FROM audit WHERE at<=?', now - 30 * day)
  }
  status(account: string): Status {
    const row = this.one('SELECT status FROM members WHERE account=?', account)
    return row ? z.enum(statuses).parse(row.status) : 'active'
  }
  signup(): SignupMode {
    const row = this.one("SELECT value FROM settings WHERE key='signup'")
    const mode = z.enum(signupModes).safeParse(row?.value)
    return mode.success ? mode.data : 'approval'
  }
  setSignup(mode: SignupMode) {
    this.run("INSERT INTO settings VALUES('signup',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", mode)
  }
  start(account: string) {
    const now = this.now()
    // A blocked account gets no session, whichever way it signs in.
    if (this.status(account) === 'blocked') throw new Refusal(403)
    this.run(
      `INSERT INTO members(account,status,seen) VALUES(?,'active',?)
      ON CONFLICT(account) DO UPDATE SET seen=excluded.seen`,
      account,
      now,
    )
    const access = random(),
      refresh = random(),
      family = random()
    this.run(
      `INSERT INTO sessions(family,account,accessHash,accessEnd,refreshHash,expires,fresh)
      VALUES(?,?,?,?,?,?,?)`,
      family,
      account,
      digest(access),
      now + accessLife,
      digest(refresh),
      now + refreshLife,
      now,
    )
    this.log(account, 'sign-in')
    return { access, refresh }
  }
  authenticate(token: string): Session {
    const row = this.one(
      `SELECT account, family, device, fresh, expires FROM sessions
      WHERE accessHash=? AND accessEnd>? AND revoked IS NULL`,
      digest(token),
      this.now(),
    )
    if (!row) throw new Refusal()
    return session.parse(row)
  }
  rotate(previous: string) {
    const old = digest(previous)
    // Replay must commit the revocation even though the caller receives 401.
    const tokens = this.transaction(() => {
      const now = this.now()
      const row = this.one(
        'SELECT family,account FROM sessions WHERE refreshHash=? AND expires>? AND revoked IS NULL',
        old,
        now,
      )
      if (!row) {
        const used = this.one('SELECT family FROM consumed WHERE hash=?', old)
        if (used) {
          const family = id.parse(used.family)
          const owner = this.one('SELECT account FROM sessions WHERE family=?', family)
          this.run('UPDATE sessions SET revoked=? WHERE family=? AND revoked IS NULL', now, family)
          if (owner) this.log(id.parse(owner.account), 'refresh-replay')
        }
        return
      }
      const access = random(),
        refresh = random()
      const family = id.parse(row.family)
      this.run('UPDATE members SET seen=? WHERE account=?', now, id.parse(row.account))
      this.run('INSERT INTO consumed VALUES(?,?)', old, family)
      this.run(
        'UPDATE sessions SET accessHash=?, accessEnd=?, refreshHash=?, expires=? WHERE family=?',
        digest(access),
        now + accessLife,
        digest(refresh),
        now + refreshLife,
        family,
      )
      return { access, refresh }
    })
    if (!tokens) throw new Refusal()
    return tokens
  }
  logout(access: string, refresh: string) {
    // Another tab may have rotated both cookies while this logout was in flight.
    const refreshHash = digest(refresh)
    this.run(
      `UPDATE sessions SET revoked=? WHERE revoked IS NULL AND
      (accessHash=? OR refreshHash=? OR family=(SELECT family FROM consumed WHERE hash=?))`,
      this.now(),
      digest(access),
      refreshHash,
      refreshHash,
    )
  }
  revoke(account: string, device: string) {
    this.transaction(() => {
      const now = this.now()
      this.run('UPDATE devices SET revoked=? WHERE account=? AND id=? AND revoked IS NULL', now, account, device)
      this.run('UPDATE sessions SET revoked=? WHERE account=? AND device=? AND revoked IS NULL', now, account, device)
      this.log(account, 'revoke-device')
    })
  }
}
