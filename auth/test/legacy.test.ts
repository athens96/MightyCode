// The previous runtime kept the raw COSE key, browser handle and signature counter in SQLite.
// Exercise both directions without shipping the retired server or keeping any real credentials.
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test } from 'node:test'
import {
  generateAuthenticationOptions, generateRegistrationOptions,
  verifyAuthenticationResponse, verifyRegistrationResponse,
} from '@simplewebauthn/server'
import { z } from 'zod'
import { answer, computer } from './host.ts'
import { authenticator } from './passkey.ts'
import { digest, random, startServer } from './runtime.ts'

const rpID = 'desk.example.test'
const origin = 'https://' + rpID
const checks = { expectedOrigin: origin, expectedRPID: rpID, requireUserVerification: true }

test('a Node passkey and live session work after the switch, and a Rust registration works on rollback', async (t) => {
  const folder = mkdtempSync(join(tmpdir(), 'mighty-previous-'))
  t.after(() => rmSync(folder, { recursive: true, force: true }))
  const database = join(folder, 'previous.sqlite')
  const user = authenticator(origin)
  const account = random()
  const options = await generateRegistrationOptions({
    rpID, rpName: 'Mighty Code', userID: new Uint8Array(Buffer.from(account, 'base64url')),
    userName: 'Mighty Code ' + account.slice(0, 8), attestationType: 'none',
    authenticatorSelection: { residentKey: 'required', userVerification: 'required' },
  })
  const registration = await verifyRegistrationResponse({
    ...checks, response: user.register(options), expectedChallenge: options.challenge,
  })
  assert.ok(registration.verified)
  const old = registration.registrationInfo.credential
  const access = random(), refresh = random()
  const now = Math.floor(Date.now() / 1000)
  writeFileSync(database, '', { mode: 0o600, flag: 'wx' })
  const before = new DatabaseSync(database)
  try {
    before.exec(`CREATE TABLE accounts(
      id TEXT PRIMARY KEY, recovery TEXT UNIQUE NOT NULL, passkey TEXT UNIQUE NOT NULL,
      publicKey TEXT NOT NULL, counter INTEGER NOT NULL) STRICT;
    CREATE TABLE sessions(
      family TEXT PRIMARY KEY, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
      device TEXT, accessHash TEXT UNIQUE NOT NULL, accessEnd INTEGER NOT NULL,
      refreshHash TEXT UNIQUE NOT NULL, expires INTEGER NOT NULL, fresh INTEGER NOT NULL, revoked INTEGER) STRICT;`)
    before.prepare('INSERT INTO accounts VALUES(?,?,?,?,?)')
      .run(account, digest(random()), old.id, Buffer.from(old.publicKey).toString('base64url'), old.counter)
    before.prepare('INSERT INTO sessions VALUES(?,?,NULL,?,?,?,?,?,NULL)')
      .run(random(), account, digest(access), now + 900, digest(refresh), now + 30 * 86400, now)
  } finally {
    before.close()
  }

  const { url, close } = await startServer(origin, { database })
  const jar = new Map([['__Host-mc-access', access], ['__Host-mc-refresh', refresh]])
  async function post(path: string, body: unknown = {}) {
    const headers = {
      'Content-Type': 'application/json', Origin: origin, 'X-Mighty-Web': '1',
      Cookie: [...jar].map(([k, v]) => k + '=' + v).join('; '),
    }
    const res = await fetch(url + '/api/' + path, { method: 'POST', headers, body: JSON.stringify(body) })
    assert.equal(res.status, 200, path)
    for (const cookie of res.headers.getSetCookie()) {
      const [key, value] = cookie.split(';')[0]?.split('=') ?? []
      if (key) jar.set(key, value ?? '')
    }
    return res.json()
  }
  const profile = z.object({ account: z.string() })
  const fresh = authenticator(origin)
  let created: string
  try {
    assert.equal(profile.parse(await post('profile')).account, account)
    await post('refresh')
    assert.notEqual(jar.get('__Host-mc-refresh'), refresh)
    await post('logout')
    await post('login', user.login(await post('login/options')))
    assert.equal(profile.parse(await post('profile')).account, account)
    await post('logout')
    await post('register', fresh.register(await post('register/options')))
    created = profile.parse(await post('profile')).account
  } finally {
    await close()
  }
  const after = new DatabaseSync(database, { readOnly: true })
  try {
    assert.equal(after.prepare('SELECT counter FROM accounts WHERE id=?').get(account)?.counter, 1)
    const row = z.object({ passkey: z.string(), publicKey: z.string(), counter: z.number() })
      .parse(after.prepare('SELECT passkey, publicKey, counter FROM accounts WHERE id=?').get(created))
    const login = await generateAuthenticationOptions({ rpID, userVerification: 'required' })
    const verified = await verifyAuthenticationResponse({
      ...checks, response: fresh.login(login), expectedChallenge: login.challenge,
      credential: { id: row.passkey, publicKey: new Uint8Array(Buffer.from(row.publicKey, 'base64url')), counter: row.counter },
    })
    assert.ok(verified.verified)
  } finally {
    after.close()
  }
})

test('computers can still begin linking after a rollback to a Node build with MC-510 and the return (MC-520)', async (t) => {
  const folder = mkdtempSync(join(tmpdir(), 'mighty-rollback-'))
  t.after(() => rmSync(folder, { recursive: true, force: true }))
  const database = join(folder, 'previous.sqlite')
  writeFileSync(database, '', { mode: 0o600, flag: 'wx' })
  const before = new DatabaseSync(database)
  before.exec(`CREATE TABLE linking(
    codeHash TEXT PRIMARY KEY, attempt TEXT UNIQUE NOT NULL, serverId TEXT NOT NULL,
    name TEXT NOT NULL, platform TEXT NOT NULL, publicKey TEXT NOT NULL, secretHash TEXT NOT NULL,
    expires INTEGER NOT NULL, account TEXT) STRICT`)
  before.close()

  const bearer = random()
  const { machine, privateKey } = computer()
  async function begin() {
    const { url, close } = await startServer(origin, { database })
    async function post(path: string, body: unknown = {}) {
      const headers = { 'Content-Type': 'application/json', Authorization: 'Bearer ' + bearer }
      const res = await fetch(url + '/api/host/' + path, { method: 'POST', headers, body: JSON.stringify(body) })
      assert.equal(res.status, 200, path)
      return res.json()
    }
    try {
      const challenge = z.object({ nonce: z.string(), key: z.string() }).parse(await post('challenge'))
      const link = z.object({ attempt: z.string() })
        .parse(await post('begin', { ...answer(origin, machine, privateKey, digest(bearer), challenge), short: true }))
      assert.deepEqual(await post('poll', link), { pending: true })
    } finally {
      await close()
    }
  }
  await begin()
  // The statements of the Node builds, on the table as the Rust server left it.
  const rolledBack = new DatabaseSync(database)
  const row = () => [random(), random(), machine.serverId, 'Computer', 'darwin', machine.publicKey, random(), 4_000_000_000]
  try {
    // 8e570c494, before MC-510: why auth/deploy/vm/runtime.sh refuses that target.
    assert.throws(
      () => rolledBack.prepare('INSERT INTO linking VALUES(?,?,?,?,?,?,?,?,NULL)').run(...row()),
      /has 11 columns but 9 values/,
    )
    // bfb86d0fa54b
    rolledBack.prepare(`INSERT INTO linking(codeHash,attempt,serverId,name,platform,publicKey,secretHash,expires,account,client,ticket)
        VALUES(?,?,?,?,?,?,?,?,NULL,?,?)`).run(...row(), random(), random())
  } finally {
    rolledBack.close()
  }
  await begin()
})
