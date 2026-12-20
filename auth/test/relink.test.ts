import assert from 'node:assert/strict'
import test from 'node:test'
import { Devices } from '../src/devices.ts'
import { Store, certificateLife, digest, random } from '../src/store.ts'
import { begin, computer } from './host.ts'
import { signingPair } from './passkey.ts'

test('the first host poll includes this account’s revocations even if the next sync is offline', (t) => {
  let now = 1_800_000_000
  const db = new Store(':memory:', () => now)
  t.after(() => db.db.close())
  const service = new Devices(db, signingPair().privateKey, 'https://studio.example.test')
  function account() {
    const owner = random()
    db.run('INSERT INTO accounts VALUES(?,?,?,?,?)', owner, random(), random(), random(), 0)
    const device = random()
    db.run('INSERT INTO devices VALUES(?,?,?,?,?,NULL)', owner, device, 'Browser', random(), now * 1000)
    const old = db.start(owner)
    const family = db.authenticate(old.access).family
    db.logout(old.access, old.refresh)
    db.revoke(owner, device)
    return { owner, device, family }
  }
  const { owner, device, family } = account()
  account()
  const session = db.authenticate(db.start(owner).access)
  const host = computer('Local', 'win32')
  const { machine } = host
  const bearer = digest(random())
  const { code, attempt, issuer } = begin(service, host, bearer)
  const pending = service.poll(attempt, bearer)
  assert.deepEqual(pending, { pending: true })
  service.confirm(session, code, service.inspect(code).fingerprint)
  const revoked = { issuer, account: owner, devices: [device], sessions: [family] }
  assert.deepEqual(service.poll(attempt, bearer), { pending: false, ...revoked })
  assert.deepEqual(service.sync(machine.serverId, bearer, false), revoked)
  now += certificateLife + 1
  assert.deepEqual(service.sync(machine.serverId, bearer, false), { ...revoked, sessions: [] })
})
