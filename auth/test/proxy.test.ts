import assert from 'node:assert/strict'
import test, { type TestContext } from 'node:test'
import { authenticator } from './passkey.ts'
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

test('one IPv6 /56 cannot push out the passkey login another network has started (MC-505)', async (t) => {
  const { url, close } = await startServer(origin, { trustProxy: true })
  t.after(close)
  async function post(ip: string, path: string, body: unknown = {}, flow = '') {
    const res = await fetch(url + '/api/' + path, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json', Origin: origin, 'X-Mighty-Web': '1', 'X-Real-IP': ip,
        Cookie: '__Host-mc-flow=' + flow,
      },
      body: JSON.stringify(body),
    })
    const cookie = res.headers.getSetCookie().find((c) => c.startsWith('__Host-mc-flow='))
    const answer: unknown = await res.json()
    return { status: res.status, answer, flow: cookie?.split(';')[0]?.split('=')[1] ?? '' }
  }
  const victim = '192.0.2.50'
  const user = authenticator(origin)
  const signup = await post(victim, 'register/options')
  assert.equal((await post(victim, 'register', user.register(signup.answer), signup.flow)).status, 200)

  const started = await post(victim, 'login/options')
  // Every /64 stays inside its own limits: 8 flows, 20 requests a minute.
  for (let n = 0; n < 256; n++) {
    const ip = '2001:db8:7:' + (0x4200 + n).toString(16) + '::1'
    const answers = await Promise.all(Array.from({ length: 8 }, () => post(ip, 'login/options')))
    assert.ok(answers.every((a) => a.status === 200))
  }
  assert.equal((await post(victim, 'login', user.login(started.answer), started.flow)).status, 200)
})
