import assert from 'node:assert/strict'
import test from 'node:test'
import { authenticator } from './passkey.ts'
import { startServer } from './runtime.ts'

const origin = 'https://desk.example.test'

test('a browser that signs in again leaves no earlier session of its own behind', async (t) => {
  const { url, db, close } = await startServer(origin)
  t.after(close)
  const cookies = new Map<string, string>()
  async function post(path: string, body: unknown = {}) {
    const res = await fetch(url + '/api/' + path, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Origin: origin,
        'X-Mighty-Web': '1',
        Cookie: [...cookies].map(([k, v]) => k + '=' + v).join('; '),
      },
      body: JSON.stringify(body),
    })
    const result: unknown = await res.json()
    assert.equal(res.status, 200, path + ' ' + JSON.stringify(result))
    for (const value of res.headers.getSetCookie()) {
      const [key, content] = value.split(';')[0]?.split('=') ?? []
      if (key) cookies.set(key, content ?? '')
    }
    return result
  }
  const open = () => db.prepare('SELECT rowid FROM sessions WHERE revoked IS NULL').all().length
  const passkey = authenticator(origin)
  await post('register', passkey.register(await post('register/options')))
  assert.equal(open(), 1)
  await post('login', passkey.login(await post('login/options')))
  assert.equal(open(), 1, 'the login')
  await post('register', authenticator(origin).register(await post('register/options')))
  assert.equal(open(), 1, 'another account')
})
