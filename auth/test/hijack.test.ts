import assert from 'node:assert/strict'
import { createPrivateKey, createPublicKey, diffieHellman } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import test, { type TestContext } from 'node:test'
import { Devices, hostProof } from '../src/devices.ts'
import { digest, minute, random, Store } from '../src/store.ts'
import { answer, begin, computer } from './host.ts'
import { signingPair } from './passkey.ts'

const origin = 'https://studio.example.test'
const accountOf = (result: object) => ('account' in result ? result.account : undefined)
const keys = (computers: object[]) => computers.map((c) => ('publicKey' in c ? c.publicKey : undefined))

function fixture(t: TestContext) {
  let now = 1_800_000_000
  const db = new Store(':memory:', () => now)
  t.after(() => db.db.close())
  const devices = new Devices(db, signingPair().privateKey, origin)
  function account() {
    const owner = random()
    db.run('INSERT INTO accounts VALUES(?,?,?,?,?)', owner, random(), random(), random(), 0)
    return db.authenticate(db.start(owner).access)
  }
  return { db, devices, account, advance: (seconds: number) => (now += seconds) }
}

test('a host without a proof (0.8.6-0.8.8) is told to update', (t) => {
  const { devices } = fixture(t)
  const { machine } = computer()
  assert.throws(() => devices.begin(machine, digest(random())), { status: 426 })
})

test('only the holder of the listed key, with the bearer that asked, inside two minutes, can begin (MC-469)', (t) => {
  const { devices, advance } = fixture(t)
  const victim = computer()
  const attacker = computer()
  const bearer = digest(random())
  // The serverId and the public key are known to the relay and to paired devices; the private key is not.
  const copied = answer(origin, victim.machine, attacker.privateKey, bearer, devices.challenge(bearer))
  assert.throws(() => devices.begin(copied, bearer), { status: 403 })
  // A proof for one bearer does not work with another.
  const genuine = answer(origin, victim.machine, victim.privateKey, bearer, devices.challenge(bearer))
  assert.throws(() => devices.begin(genuine, digest(random())), { status: 403 })
  // A proof for another service does not work here.
  const challenge = devices.challenge(bearer)
  const elsewhere = answer('https://other.example.test', victim.machine, victim.privateKey, bearer, challenge)
  assert.throws(() => devices.begin(elsewhere, bearer), { status: 403 })
  // A key whose shared secret is zero proves nothing.
  const zero = { ...victim.machine, publicKey: Buffer.alloc(32).toString('base64') }
  assert.throws(() => devices.begin({ ...genuine, publicKey: zero.publicKey }, bearer), { status: 403 })
  advance(2 * minute)
  assert.throws(() => devices.begin(genuine, bearer), { status: 403 })
  assert.ok(begin(devices, victim, bearer).code)
})

test('a serverId linked first by another account does not block or reach the real computer (MC-469)', (t) => {
  const { db, devices, account } = fixture(t)
  const victim = computer()
  const mallory = account()
  const owner = account()
  // The attacker lists the victim's serverId under their own key and account.
  const other = computer()
  const fake = { ...other, machine: { ...other.machine, serverId: victim.machine.serverId } }
  const fakeSecret = digest(random())
  const theirs = begin(devices, fake, fakeSecret)
  devices.confirm(mallory, theirs.code, devices.inspect(theirs.code).fingerprint)
  assert.equal(devices.poll(theirs.attempt, fakeSecret).pending, false)

  const secret = digest(random())
  const mine = begin(devices, victim, secret)
  devices.confirm(owner, mine.code, devices.inspect(mine.code).fingerprint)
  assert.equal(devices.poll(mine.attempt, secret).pending, false)
  assert.equal(accountOf(devices.sync(victim.machine.serverId, secret, false)), owner.account)
  assert.deepEqual(keys(devices.profile(owner).computers), [victim.machine.publicKey])
  // The attacker's entry stays in the attacker's account only, under the attacker's key.
  assert.deepEqual(keys(devices.profile(mallory).computers), [fake.machine.publicKey])
  // Neither side can remove the other's entry.
  devices.sync(victim.machine.serverId, fakeSecret, true)
  assert.equal(accountOf(devices.sync(victim.machine.serverId, secret, false)), owner.account)
  assert.equal(db.all('SELECT 1 FROM hosts WHERE serverId=?', victim.machine.serverId).length, 1)
})

test('a computer whose unlink reply was lost links again, and its old entry goes (MC-469)', (t) => {
  const { devices, account } = fixture(t)
  const host = computer()
  const first = account(),
    second = account()
  const secret = digest(random())
  const old = begin(devices, host, secret)
  devices.confirm(first, old.code, devices.inspect(old.code).fingerprint)
  devices.poll(old.attempt, secret)
  // The app forgot the link but the server never heard the unlink. It begins again with the same secret.
  const again = begin(devices, host, secret)
  const twice = begin(devices, host, secret)
  assert.throws(() => devices.inspect(again.code), { status: 404 })
  devices.confirm(second, twice.code, devices.inspect(twice.code).fingerprint)
  assert.equal(accountOf(devices.poll(twice.attempt, secret)), second.account)
  assert.deepEqual(devices.profile(first).computers, [])
  assert.equal(devices.profile(second).computers.length, 1)
  assert.equal(accountOf(devices.sync(host.machine.serverId, secret, false)), second.account)
})

test('the proof matches the vector the Rust host is checked against', () => {
  const pkcs8 = (byte: number) =>
    createPrivateKey({
      key: Buffer.concat([Buffer.from('302e020100300506032b656e04220420', 'hex'), Buffer.alloc(32, byte)]),
      format: 'der',
      type: 'pkcs8',
    })
  const host = pkcs8(1),
    server = pkcs8(2)
  const publicKey = Buffer.from(createPublicKey(host).export({ format: 'jwk' }).x ?? '', 'base64url').toString('base64')
  assert.equal(publicKey, 'pOCSkrZRwni5dyxWn1+puxPZBrRqtoyd+dwrRAn4ogk=')
  assert.equal(createPublicKey(server).export({ format: 'jwk' }).x, 'zo060cy2M-x7cMF4FKXHbs0CloUFDTRHRboFhw5YfVk')
  const shared = diffieHellman({ privateKey: host, publicKey: createPublicKey(server) })
  const nonce = '1800000120.' + 'A'.repeat(22) + '.' + 'B'.repeat(43)
  assert.equal(
    hostProof(shared, origin, 'ab'.repeat(32), publicKey, digest('bearer'), nonce),
    't-wVsVp-J6sBNTOJabFcc6Ln8YR4ii-fYFFU39p0EQY',
  )
})

test('a database from before 0.8.9 keeps its computers and takes one entry per account', (t) => {
  const folder = mkdtempSync(join(tmpdir(), 'mighty-hosts-'))
  t.after(() => rmSync(folder, { recursive: true, force: true }))
  const file = join(folder, 'old.sqlite')
  const old = new DatabaseSync(file)
  old.exec(`CREATE TABLE accounts(
     id TEXT PRIMARY KEY, recovery TEXT UNIQUE NOT NULL,
     passkey TEXT UNIQUE NOT NULL, publicKey TEXT NOT NULL, counter INTEGER NOT NULL) STRICT;
    CREATE TABLE hosts(
     serverId TEXT PRIMARY KEY, account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
     name TEXT NOT NULL, platform TEXT NOT NULL, publicKey TEXT NOT NULL, secretHash TEXT NOT NULL,
     lastSeen INTEGER NOT NULL) STRICT;
    INSERT INTO accounts VALUES('a','r1','p1','k',0),('b','r2','p2','k',0);
    INSERT INTO hosts VALUES('${'c'.repeat(64)}','a','Mac','darwin','key','secret',1);`)
  old.close()
  const db = new Store(file)
  try {
    db.run(`INSERT INTO hosts VALUES('${'c'.repeat(64)}','b','Mac','darwin','key','other',1)`)
    assert.equal(db.all('SELECT * FROM hosts').length, 2)
    assert.throws(() => db.run(`INSERT INTO hosts VALUES('${'c'.repeat(64)}','b','Mac','darwin','key','third',1)`))
    db.run(`DELETE FROM accounts WHERE id='a'`)
    assert.equal(db.all('SELECT * FROM hosts').length, 1)
  } finally {
    db.db.close()
  }
})

test('a code made with the owner’s serverId and another key cannot replace the owner’s computer (MC-469)', (t) => {
  const { devices, account } = fixture(t)
  const owner = account()
  const real = computer()
  const secret = digest(random())
  const linked = begin(devices, real, secret)
  devices.confirm(owner, linked.code, devices.inspect(linked.code).fingerprint)
  devices.poll(linked.attempt, secret)
  // The attacker sends the owner a code for the owner's serverId under the attacker's key.
  const other = computer()
  const phishing = { ...other, machine: { ...other.machine, serverId: real.machine.serverId } }
  const attackerSecret = digest(random())
  const bait = begin(devices, phishing, attackerSecret)
  assert.throws(() => devices.confirm(owner, bait.code, devices.inspect(bait.code).fingerprint), { status: 409 })
  assert.deepEqual(devices.poll(bait.attempt, attackerSecret), { pending: true })
  assert.deepEqual(keys(devices.profile(owner).computers), [real.machine.publicKey])
  assert.equal(accountOf(devices.sync(real.machine.serverId, secret, false)), owner.account)
  // The same computer with the same key still links again into the same account.
  const again = begin(devices, real, secret)
  devices.confirm(owner, again.code, devices.inspect(again.code).fingerprint)
  assert.equal(accountOf(devices.poll(again.attempt, secret)), owner.account)
  assert.deepEqual(keys(devices.profile(owner).computers), [real.machine.publicKey])
})
