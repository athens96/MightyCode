import assert from 'node:assert/strict'
import test, { type TestContext } from 'node:test'
import { startServer } from './runtime.ts'

const origin = 'https://desk.example.test'

async function serve(t: TestContext, trustProxy: boolean) {
  const { url, close } = await startServer(origin, { trustProxy })
  t.after(close)
  return async (ip?: string) => {
    const headers: Record<string, string> = { 'Content-Type': 'application/json', Origin: origin, 'X-Mighty-Web': '1' }
    if (ip) headers['X-Real-IP'] = ip
    const res = await fetch(url + '/api/login/options', {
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
  // Rotating through one /64 does not give a client more attempts.
  for (let i = 1; i <= 20; i++) assert.equal(await proxied('2001:db8:5:6::' + i.toString(16)), 200)
  assert.equal(await proxied('2001:db8:5:6:ffff::1'), 429)
  assert.equal(await proxied('2001:db8:5:7::1'), 200)
})
