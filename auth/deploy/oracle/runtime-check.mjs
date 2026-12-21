import { spawn, execFileSync } from 'node:child_process'
import { once } from 'node:events'
import { mkdtempSync, writeFileSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
import { generateKeyPairSync } from 'node:crypto'
import { authenticator } from '../../test/passkey.ts'
import assert from 'node:assert/strict'

// Run the packaged entry point with its production dependencies and no inherited credentials.
const cwd = resolve(process.env.CANDIDATE_AUTH || join(import.meta.dirname, '../..'))
const port = Number(process.env.PORT || 4256)
assert.ok(Number.isInteger(port) && port > 0 && port < 65536)

const workspace = mkdtempSync(join(tmpdir(), 'mc-web-runtime-'))
const signing = join(workspace, 'signing.pem'),
  db = join(workspace, 'live.sqlite'),
  backup = join(workspace, 'backup.sqlite'),
  restored = join(workspace, 'restored.sqlite')
const origin = 'https://runtime.example.test'
const url = 'http://127.0.0.1:' + port
const user = authenticator(origin)
const cookies = new Map()
const pair = generateKeyPairSync('ec', { namedCurve: 'prime256v1' })
writeFileSync(signing, pair.privateKey.export({ format: 'pem', type: 'pkcs8' }), { flag: 'wx', mode: 0o600 })

const env = { PATH: process.env.PATH, WEB_ORIGIN: origin, MC_SIGNING_KEY: signing, PORT: port, MC_BEHIND_CADDY: '0', MC_PASSKEY_SIGNUP: '1' }

async function withServer(file, run) {
  const child = spawn(process.execPath, ['src/main.ts'], {
    cwd,
    env: { ...env, MC_DATABASE: file },
    stdio: ['ignore', 'ignore', 'inherit'],
  })
  const exit = once(child, 'exit')
  try {
    let ready = false
    for (let i = 0; i < 80; i++) {
      if (child.exitCode !== null) throw Error('Backend did not start')
      try {
        const health = await fetch(url + '/healthz', { signal: AbortSignal.timeout(500), redirect: 'error' })
        if (health.status === 200 && (await health.json()).ok === true && statSync(file).isFile()) {
          ready = true
          break
        }
      } catch {}
      await wait(80)
    }
    assert.equal(ready, true)
    assert.equal(statSync(file).mode & 0o077, 0)
    await run()
  } finally {
    if (child.exitCode === null) child.kill('SIGTERM')
    const [code] = await exit
    assert.equal(code, 0)
  }
}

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

function copy(mode, source, dest) {
  execFileSync(process.execPath, ['src/snapshot.ts', mode, source, dest], { cwd, stdio: 'pipe' })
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
    'Packaged Node entry succeeded: fresh start, WAL backup, graceful restart, session refresh, restore, new passkey login and logout',
  )
} finally {
  rmSync(workspace, { force: true, recursive: true })
}
