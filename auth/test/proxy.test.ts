import assert from 'node:assert/strict'
import { once } from 'node:events'
import test, { type TestContext } from 'node:test'
import { accountServer, listening } from '../src/server.ts'
import { Store } from '../src/store.ts'
import { signingPair } from './passkey.ts'

const origin = 'https://desk.example.test'

test('the listen address and the proxy header follow the environment', () => {
  assert.deepEqual(listening({}), { host: '127.0.0.1', port: 8080, trustProxy: false })
  // The Docker deployment behind Caddy keeps listening on every interface.
  assert.deepEqual(listening({ MC_BEHIND_CADDY: '1', PORT: '9000' }), {
    host: '0.0.0.0',
    port: 9000,
    trustProxy: true,
  })
  // nginx on the same machine: loopback only, and its X-Real-IP is the client address.
  assert.deepEqual(listening({ MC_TRUST_PROXY: '1' }), { host: '127.0.0.1', port: 8080, trustProxy: true })
  // auth/deploy/vm/mighty-code-auth.service
  assert.deepEqual(listening({ HOST: '127.0.0.1', PORT: '5310', MC_TRUST_PROXY: '1' }), {
    host: '127.0.0.1',
    port: 5310,
    trustProxy: true,
  })
  assert.deepEqual(listening({ MC_TRUST_PROXY: '0', HOST: '::1' }), { host: '::1', port: 8080, trustProxy: false })
  assert.throws(() => listening({ PORT: 'http' }))
  assert.throws(() => listening({ MC_TRUST_PROXY: 'yes' }))
})

async function serve(t: TestContext, trustProxy: boolean) {
  const store = new Store(':memory:')
  const api = accountServer({ store, origin, key: signingPair().privateKey, trustProxy })
  api.listen(0, '127.0.0.1')
  await once(api, 'listening')
  t.after(() => {
    api.closeAllConnections()
    api.close()
    store.db.close()
  })
  const address = api.address()
  assert.ok(address && typeof address === 'object')
  return async (ip?: string) => {
    const headers: Record<string, string> = { 'Content-Type': 'application/json', Origin: origin, 'X-Mighty-Web': '1' }
    if (ip) headers['X-Real-IP'] = ip
    const res = await fetch(`http://127.0.0.1:${address.port}/api/login/options`, {
      method: 'POST',
      headers,
      body: '{}',
    })
    await res.text()
    return res.status
  }
}

test('X-Real-IP is ignored unless the proxy is trusted', async (t) => {
  const direct = await serve(t, false)
  const statuses = []
  for (let i = 0; i < 21; i++) statuses.push(await direct('192.0.2.' + i))
  assert.deepEqual(statuses.slice(0, 20), Array(20).fill(200))
  assert.equal(statuses[20], 429)

  const proxied = await serve(t, true)
  for (let i = 0; i < 21; i++) assert.equal(await proxied('192.0.2.' + i), 200)
  assert.equal(await proxied(), 400)
})
