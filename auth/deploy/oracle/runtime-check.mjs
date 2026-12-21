import assert from 'node:assert/strict'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { authenticator } from '../../test/passkey.ts'
import { copy, signingKey, withAccount } from './runtime.mjs'

const port = Number(process.env.PORT || 4256)
assert.ok(Number.isInteger(port) && port > 0 && port < 65536)

const workspace = mkdtempSync(join(tmpdir(), 'mc-web-runtime-'))
const signing = signingKey(workspace),
  db = join(workspace, 'live.sqlite'),
  backup = join(workspace, 'backup.sqlite'),
  restored = join(workspace, 'restored.sqlite')
const origin = 'https://runtime.example.test'
const url = 'http://127.0.0.1:' + port
const user = authenticator(origin)
const cookies = new Map()
const withServer = (db, run) => withAccount({ db, signing, origin, port, signup: true }, run)

async function send(path, body = {}, status = 200) {
  const response = await fetch(url + '/api/' + path, {
    method: 'POST',
    redirect: 'error',
    signal: AbortSignal.timeout(5000),
    body: JSON.stringify(body),
    headers: {
      Origin: origin,
      'Content-Type': 'application/json',
      'X-Mighty-Web': '1',
      Cookie: [...cookies].map(([k, v]) => k + '=' + v).join('; '),
    },
  })
  assert.equal(response.status, status, path)
  for (const raw of response.headers.getSetCookie()) {
    const [key, value] = raw.split(';')[0].split('=')
    if (value) cookies.set(key, value)
    else cookies.delete(key)
  }
  return response.json()
}

try {
  let owner, original
  await withServer(db, async () => {
    const options = await send('register/options')
    await send('register', user.register(options))
    owner = (await send('profile')).account
    assert.equal(owner.length, 43)
    original = new Map(cookies)
    copy('backup', db, backup)
  })
  await withServer(db, async () => {
    assert.ok((await send('profile')).account === owner)
    await send('refresh')
    assert.ok((await send('profile')).account === owner)
  })
  copy('restore', backup, restored)
  await withServer(restored, async () => {
    // Probe with the exact cookies from backup time, before the later refresh rotated them.
    cookies.clear()
    for (const [k, v] of original) cookies.set(k, v)
    await send('profile', {}, 401)
    await send('refresh', {}, 401)
    const prompt = await send('login/options')
    await send('login', user.login(prompt))
    assert.ok((await send('profile')).account === owner)
    await send('logout')
    await send('profile', {}, 401)
  })
  console.log(
    'Packaged Rust server passed fresh start, WAL backup, graceful restart, session refresh, restore, new passkey login and logout',
  )
} finally {
  rmSync(workspace, { force: true, recursive: true })
}
