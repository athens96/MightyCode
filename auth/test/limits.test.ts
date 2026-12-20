import assert from 'node:assert/strict'
import test from 'node:test'
import { Passkeys } from '../src/passkeys.ts'
import { Attempts } from '../src/server.ts'
import { digest, minute, Store } from '../src/store.ts'
import { authenticator } from './passkey.ts'

const origin = 'https://studio.example.test'

test('a few addresses that keep opening login flows do not lock out a new address or a flow in progress (MC-500)', async (t) => {
  const db = new Store(':memory:')
  t.after(() => db.db.close())
  const passkeys = new Passkeys(db, origin)
  const passkey = authenticator(origin)
  const signup = await passkeys.beginRegistration(undefined, digest('owner'))
  await passkeys.register(signup.ticket, passkey.register(signup.options))
  const mine = await passkeys.beginLogin(digest('owner'))
  for (let round = 0; round < 150; round++)
    for (let address = 0; address < 15; address++) await passkeys.beginLogin(digest('flood ' + address))
  await passkeys.beginLogin(digest('newcomer'))
  await passkeys.beginRegistration(undefined, digest('newcomer'))
  assert.ok(await passkeys.login(mine.ticket, passkey.login(mine.options)))
})

test('one address keeps only its newest few flows', async (t) => {
  const db = new Store(':memory:')
  t.after(() => db.db.close())
  const passkeys = new Passkeys(db, origin)
  const passkey = authenticator(origin)
  const signup = await passkeys.beginRegistration(undefined, digest('owner'))
  await passkeys.register(signup.ticket, passkey.register(signup.options))
  const first = await passkeys.beginLogin(digest('owner'))
  for (let i = 0; i < 20; i++) await passkeys.beginLogin(digest('owner'))
  const last = await passkeys.beginLogin(digest('owner'))
  await assert.rejects(passkeys.login(first.ticket, passkey.login(first.options)), { status: 401 })
  assert.ok(await passkeys.login(last.ticket, passkey.login(last.options, 2)))
})

test('a full rate-limit table makes room for a new key instead of refusing everyone (MC-500)', () => {
  const now = 1_800_000_000
  const limiter = new Attempts()
  for (let i = 0; i < 4096; i++) limiter.take('address ' + i, 20, now)
  limiter.take('newcomer', 20, now + 1)
  for (let i = 1; i < 20; i++) limiter.take('newcomer', 20, now + 1)
  assert.throws(() => limiter.take('newcomer', 20, now + 1), { status: 429 })
  // An address whose window ended starts a new one.
  limiter.take('newcomer', 20, now + minute + 2)
})
