import test from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { fileURLToPath } from 'node:url'
import { Devices } from '../src/devices.ts'
import { Store, random } from '../src/store.ts'
import { begin, computer } from './host.ts'
import { signingPair } from './passkey.ts'

const cli = fileURLToPath(new URL('../src/snapshot.ts', import.meta.url))
function run(action: 'backup' | 'restore', from: string, to: string) {
  execFileSync(process.execPath, [cli, action, from, to], { stdio: 'pipe' })
}

test('restore preserves the account and computer but requires new login, browser approval and linking codes', (t) => {
  const folder = mkdtempSync(join(tmpdir(), 'mighty-restore-'))
  t.after(() => rmSync(folder, { recursive: true, force: true }))
  const source = join(folder, 'active.sqlite')
  const saved = join(folder, 'snapshot.sqlite')
  const restored = join(folder, 'restored.sqlite')
  const db = new Store(source)
  const owner = random()
  const device = random()
  const signer = signingPair().privateKey
  const hosts = new Devices(db, signer, 'https://studio.example.test')
  const bearer = random()
  const host = computer('QA')
  const { machine } = host
  try {
    db.run('INSERT INTO accounts VALUES(?,?,?,?,?)', owner, random(), random(), random(), 0)
    db.run('INSERT INTO devices VALUES(?,?,?,?,?,NULL)', owner, device, 'QA browser', random(), db.now() * 1000)
    const tokens = db.start(owner)
    const session = db.authenticate(tokens.access)
    const first = begin(hosts, host, bearer)
    hosts.confirm(session, first.code, hosts.inspect(first.code).fingerprint)
    hosts.poll(first.attempt, bearer)
    const elsewhere = { ...host, machine: { ...machine, serverId: randomBytes(32).toString('hex') } }
    const pending = begin(hosts, elsewhere, bearer)
    run('backup', source, saved)
    const before = readFileSync(saved)
    run('restore', saved, restored)
    assert.ok(before.equals(readFileSync(saved)))
    assert.equal(db.authenticate(tokens.access).account, owner)
    assert.equal(hosts.inspect(pending.code).fingerprint.length, 43)
    const copy = new Store(restored)
    try {
      const restoredHosts = new Devices(copy, signer, 'https://studio.example.test')
      assert.equal(copy.one('SELECT id FROM accounts')?.id, owner)
      assert.throws(() => copy.authenticate(tokens.access))
      assert.throws(() => copy.rotate(tokens.refresh))
      assert.throws(() => restoredHosts.inspect(pending.code))
      assert.deepEqual(restoredHosts.sync(machine.serverId, bearer, false), {
        account: owner,
        issuer: hosts.issuer,
        devices: [device],
        sessions: [session.family],
      })
      assert.equal(copy.one('PRAGMA integrity_check')?.integrity_check, 'ok')
      assert.equal(copy.one('PRAGMA foreign_key_check'), undefined)
    } finally {
      copy.db.close()
    }
    assert.throws(() => run('restore', saved, source))
    assert.equal(db.authenticate(tokens.access).account, owner)
    const stale = join(folder, 'stale.sqlite')
    writeFileSync(stale + '-wal', 'previous database')
    assert.throws(() => run('restore', saved, stale))
    assert.equal(readFileSync(stale + '-wal', 'utf8'), 'previous database')
  } finally {
    db.db.close()
  }
})
