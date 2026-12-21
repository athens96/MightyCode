import assert from 'node:assert/strict'
import { once } from 'node:events'
import { mkdtempSync, rmSync } from 'node:fs'
import { request } from 'node:http'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test } from 'node:test'
import { startServer } from './runtime.ts'

const origin = 'https://studio.example.test'
const headers = { Origin: origin, 'X-Mighty-Web': '1', 'Content-Type': 'application/json' }

test('a production-style process needs a configured Google client and never offers passkey signup', async (t) => {
  const { url, close } = await startServer(origin, { passkeySignup: false })
  t.after(close)
  for (const [path, status] of [
    ['register/options', 404], ['recover/options', 404], ['register', 404],
    ['google/start', 503], ['login/options', 200],
  ] as const) {
    const response = await fetch(url + '/api/' + path, { headers, method: 'POST', body: '{}' })
    assert.equal(response.status, status, path)
    if (status !== 200) assert.deepEqual(await response.json(), { error: status })
    else await response.text()
  }
  const result = await fetch(url + '/api/google/callback?code=fixture', { redirect: 'manual' })
  assert.equal(result.status, 303)
  assert.equal(result.headers.get('location'), '/#signin=failed')
})

test('SIGTERM drains an accepted request and persists final refusal counts', {
  skip: process.platform === 'win32', timeout: 35_000,
}, async (t) => {
  const folder = mkdtempSync(join(tmpdir(), 'mighty-drain-'))
  t.after(() => rmSync(folder, { recursive: true, force: true }))
  const database = join(folder, 'restart.sqlite')
  const { url, close } = await startServer(origin, { database })
  const req = request(url + '/api/profile', {
    method: 'POST', headers: { ...headers, Expect: '100-continue', 'Content-Length': '2' },
  })
  let stopping: Promise<void> | undefined
  try {
    const ready = once(req, 'continue')
    const replied = once(req, 'response')
    req.flushHeaders()
    await ready
    // Hyper has accepted the request, but the handler is still waiting for its body.
    stopping = close()
    req.end('{}')
    const [response] = await replied
    assert.equal(response.statusCode, 401)
    response.resume()
    await once(response, 'end')
  } finally {
    req.destroy()
    await (stopping ?? close())
  }
  const persisted = new DatabaseSync(database, { readOnly: true })
  try {
    assert.equal(persisted.prepare("SELECT sum(n) AS count FROM refusals WHERE event='denied'").get()?.count, 1)
  } finally {
    persisted.close()
  }
})
