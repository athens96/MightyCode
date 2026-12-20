import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import test, { type TestContext } from 'node:test'
import { Devices } from '../src/devices.ts'
import { Passkeys } from '../src/passkeys.ts'
import { digest, random, Refusal, type Session, Store } from '../src/store.ts'
import { authenticator, signingPair } from './passkey.ts'

function fixture(t: TestContext) {
  const origin = 'https://studio.example.test'
  const db = new Store(':memory:')
  t.after(() => db.db.close())
  const devices = new Devices(db, signingPair().privateKey)
  const passkeys = new Passkeys(db, origin)
  async function register(recovery?: string) {
    const flow = await passkeys.beginRegistration(recovery, digest('tester'))
    const result = await passkeys.register(flow.ticket, authenticator(origin).register(flow.options))
    return { ...result, session: db.authenticate(result.tokens.access) }
  }
  function computer() {
    const machine = {
      serverId: randomBytes(32).toString('hex'),
      publicKey: randomBytes(32).toString('base64'),
      name: 'Computer',
      platform: 'darwin',
    }
    const secret = digest(random())
    return {
      approve(session: Session) {
        const { code, attempt } = devices.begin(machine, secret)
        devices.confirm(session, code, devices.inspect(code).fingerprint)
        return {
          poll() {
            const result = devices.poll(attempt, secret)
            assert.ok('account' in result)
            return result
          },
        }
      },
      sync() {
        const result = devices.sync(machine.serverId, secret, false)
        assert.ok('account' in result)
        return result
      },
      unlink: () => devices.sync(machine.serverId, secret, true),
    }
  }
  return { db, register, computer }
}

test('logout sent before another tab refreshed still revokes the session and notifies the host', async (t) => {
  const { db, register, computer } = fixture(t)
  const { session, tokens } = await register()
  const host = computer()
  host.approve(session).poll()
  const independent = db.start(session.account)
  const current = db.rotate(tokens.refresh)
  assert.equal(db.authenticate(current.access).family, session.family)

  // The logout request arrives with the cookies captured before the refresh response.
  db.logout(tokens.access, tokens.refresh)
  assert.throws(() => db.authenticate(current.access), Refusal)
  assert.throws(() => db.rotate(current.refresh), Refusal)
  assert.deepEqual(host.sync().sessions, [session.family])
  assert.equal(db.authenticate(independent.access).account, session.account)
})

test('passkey recovery cancels unfinished approvals only for the recovered account', async (t) => {
  const { register, computer } = fixture(t)
  const owner = await register()
  const other = await register()
  const linked = computer()
  linked.approve(owner.session).poll()
  const pending = computer()
  const previousApproval = pending.approve(owner.session)
  const unrelated = computer().approve(other.session)

  const restored = await register(owner.recovery)
  assert.throws(previousApproval.poll, { status: 404 })
  assert.equal(unrelated.poll().account, other.session.account)
  assert.equal(linked.sync().account, restored.session.account)
  assert.equal(pending.approve(restored.session).poll().account, restored.session.account)
})

test('an overlapping approval cannot reattach an unlinked computer without a new confirmation', async (t) => {
  const { register, computer } = fixture(t)
  const { session } = await register()
  const host = computer()
  const old = host.approve(session)
  const latest = host.approve(session)
  const separate = computer().approve(session)
  assert.equal(latest.poll().account, session.account)
  host.unlink()

  assert.throws(old.poll, { status: 404 })
  assert.throws(host.sync, { status: 401 })
  assert.equal(separate.poll().account, session.account)
  assert.equal(host.approve(session).poll().account, session.account)
})

test('cleanup retires overlapping approvals already present when the service upgrades', async (t) => {
  const { db, register, computer } = fixture(t)
  const { session } = await register()
  const host = computer()
  const stale = host.approve(session)
  // A previous build could leave a pending row for an already linked computer.
  db.run(
    `INSERT INTO hosts(serverId,account,name,platform,publicKey,secretHash,lastSeen)
    SELECT serverId,account,name,platform,publicKey,secretHash,? FROM linking`,
    db.now() * 1000,
  )
  const separate = computer().approve(session)

  db.prune()
  host.unlink()
  assert.throws(stale.poll, { status: 404 })
  assert.equal(separate.poll().account, session.account)
})
