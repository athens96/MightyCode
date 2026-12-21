import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { z } from 'zod'
import { day, id, Refusal, signupModes, statuses, type Store } from './store.ts'

/** Where the admin screen reads the deployment's facts. All optional: a missing one shows as unknown. */
export type Service = { started: number; releaseFile?: string; backups?: string }
const count = (store: Store, sql: string, ...params: (string | number)[]) =>
  z.number().parse(store.one(sql, ...params)?.n ?? 0)
const release = /^[a-z0-9][a-z0-9._-]{0,62}$/
const action = z.strictObject({
  id,
  action: z.enum(['approve', 'block', 'unblock', 'signout', 'delete']),
  confirm: z.literal(true).optional(),
})

/**
 * The admin is whoever signed in with Google with a verified email on the server's admin list (`data/admins`).
 * The list lives on the server, not in the repository, and an admin cannot be blocked or deleted from the web.
 * Each listed email is bound to the Google account (`sub`) that first signed in with it (MC-512): a different Google
 * account that later shows the same email, a reassigned address for example, is not admin.
 */
export class Admin {
  readonly store: Store
  readonly emails: ReadonlySet<string>
  readonly service: Service
  constructor(store: Store, emails: Iterable<string>, service: Service) {
    this.store = store
    this.emails = new Set([...emails].map((email) => email.trim().toLowerCase()).filter(Boolean))
    this.service = service
    // Admins from before the binding: an email with exactly one Google account already signed in keeps that account.
    for (const email of this.emails) {
      if (store.one('SELECT 1 FROM admins WHERE email=?', email)) continue
      const subs = store.all('SELECT DISTINCT sub FROM members WHERE email=? AND sub IS NOT NULL', email)
      if (subs.length === 1) this.bind(email, z.string().parse(subs[0]?.sub))
    }
  }
  private bind(email: string, sub: string) {
    this.store.run('INSERT INTO admins VALUES(?,?,?) ON CONFLICT(email) DO NOTHING', email, sub, this.store.now())
    this.store.log(null, 'admin-bind')
  }
  isAdmin(account: string) {
    const row = this.store.one(
      'SELECT m.email FROM members m JOIN admins b ON b.email=m.email AND b.sub=m.sub WHERE m.account=?',
      account,
    )
    return typeof row?.email === 'string' && this.emails.has(row.email)
  }
  /** At a Google sign-in: whether this Google account is the admin for its email. The first one binds the email. */
  claim(email: string, sub: string) {
    const address = email.toLowerCase()
    if (!this.emails.has(address)) return false
    const row = this.store.one('SELECT sub FROM admins WHERE email=?', address)
    if (!row) {
      this.bind(address, sub)
      return true
    }
    return row.sub === sub
  }
  private backups() {
    if (!this.service.backups) return { last: null, count: 0 }
    try {
      const files = readdirSync(this.service.backups).filter((name) => !name.startsWith('.'))
      let last: number | null = null
      for (const name of files) {
        const time = Math.floor(statSync(join(this.service.backups, name)).mtimeMs / 1000)
        if (last === null || time > last) last = time
      }
      return { last, count: files.length }
    } catch {
      return { last: null, count: 0 }
    }
  }
  private release() {
    if (!this.service.releaseFile) return null
    try {
      const text = readFileSync(this.service.releaseFile, 'utf8').trim()
      return release.test(text) ? text : null
    } catch {
      return null
    }
  }
  overview() {
    const db = this.store
    const now = db.now()
    const pages = z.number().parse(db.one('PRAGMA page_count')?.page_count ?? 0)
    const size = z.number().parse(db.one('PRAGMA page_size')?.page_size ?? 0)
    const total = count(db, 'SELECT count(*) AS n FROM accounts')
    const byStatus = (status: string) => count(db, 'SELECT count(*) AS n FROM members WHERE status=?', status)
    const pending = byStatus('pending'),
      blocked = byStatus('blocked')
    const since = now - day
    const events = (event: string) => count(db, 'SELECT count(*) AS n FROM audit WHERE event=? AND at>?', event, since)
    return {
      release: this.release(),
      started: this.service.started,
      now,
      node: process.version,
      dbBytes: pages * size,
      backup: this.backups(),
      signup: db.signup(),
      accounts: { total, active: total - pending - blocked, pending, blocked },
      hosts: count(db, 'SELECT count(*) AS n FROM hosts'),
      devices: count(db, 'SELECT count(*) AS n FROM devices WHERE revoked IS NULL'),
      sessions: count(db, 'SELECT count(*) AS n FROM sessions WHERE revoked IS NULL AND expires>?', now),
      events: {
        signIn: events('sign-in'),
        denied: db.refusals('denied', since),
        rateLimit: db.refusals('rate-limit', since),
      },
    }
  }
  accounts() {
    const rows = this.store.all(`
      SELECT a.id, m.email, m.name, coalesce(m.status,'active') AS status, m.created, m.seen, m.sub IS NOT NULL AS google,
        EXISTS(SELECT 1 FROM admins b WHERE b.email=m.email AND b.sub=m.sub) AS bound,
        (SELECT count(*) FROM hosts h WHERE h.account=a.id) AS hosts,
        (SELECT count(*) FROM devices d WHERE d.account=a.id AND d.revoked IS NULL) AS devices
      FROM accounts a LEFT JOIN members m ON m.account=a.id
      ORDER BY coalesce(m.status,'active')='pending' DESC, m.seen IS NULL, m.seen DESC, a.id`)
    return {
      accounts: rows.map((row) => {
        const email = z.string().nullable().parse(row.email)
        const google = row.google === 1
        return {
          id: id.parse(row.id),
          email,
          name: z.string().nullable().parse(row.name),
          status: z.enum(statuses).parse(row.status),
          admin: google && row.bound === 1 && email !== null && this.emails.has(email),
          created: z.number().nullable().parse(row.created),
          seen: z.number().nullable().parse(row.seen),
          hosts: z.number().parse(row.hosts),
          devices: z.number().parse(row.devices),
          google,
        }
      }),
    }
  }
  act(body: unknown) {
    const { id: account, action: what, confirm } = action.parse(body)
    const db = this.store
    if (!db.one('SELECT 1 FROM accounts WHERE id=?', account)) throw new Refusal(404)
    if (this.isAdmin(account)) throw new Refusal(409)
    const now = db.now()
    const setStatus = (status: string) =>
      db.run(
        `INSERT INTO members(account,status) VALUES(?,?) ON CONFLICT(account) DO UPDATE SET status=excluded.status`,
        account,
        status,
      )
    const signOut = () =>
      db.run('UPDATE sessions SET revoked=? WHERE account=? AND revoked IS NULL', now, account)
    db.transaction(() => {
      switch (what) {
        case 'approve':
          if (db.status(account) === 'pending') setStatus('active')
          break
        case 'unblock':
          if (db.status(account) === 'blocked') setStatus('active')
          break
        case 'block':
          setStatus('blocked')
          signOut()
          // Revoked browsers reach the computers through the revocation list, so they stop at once there too.
          db.run('UPDATE devices SET revoked=? WHERE account=? AND revoked IS NULL', now, account)
          db.run('DELETE FROM linking WHERE account=?', account)
          break
        case 'signout':
          signOut()
          break
        case 'delete':
          if (!confirm) throw new Refusal(400)
          db.run('DELETE FROM accounts WHERE id=?', account)
          break
      }
      db.log(what === 'delete' ? null : account, 'admin-' + what)
    })
    return { ok: true }
  }
  setSignup(body: unknown) {
    const { mode } = z.strictObject({ mode: z.enum(signupModes) }).parse(body)
    this.store.setSignup(mode)
    this.store.log(null, 'admin-signup-' + mode)
    return { ok: true }
  }
}
