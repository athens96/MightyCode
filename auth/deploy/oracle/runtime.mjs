// Shared by the disposable local checks. Never inherit production credentials or bind a public interface.
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { generateKeyPairSync } from 'node:crypto'
import { once } from 'node:events'
import { statSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'

const directory = resolve(process.env.CANDIDATE_AUTH || join(import.meta.dirname, '../../target/debug'))
const binary = (name) => join(directory, 'mighty-code-' + name + (process.platform === 'win32' ? '.exe' : ''))
const env = { PATH: process.env.PATH }

export function signingKey(home) {
  const path = join(home, 'signing.pem')
  const pair = generateKeyPairSync('ec', { namedCurve: 'prime256v1' })
  writeFileSync(path, pair.privateKey.export({ format: 'pem', type: 'pkcs8' }), { flag: 'wx', mode: 0o600 })
  return path
}

export function copy(mode, source, dest) {
  execFileSync(binary('backup'), [mode, source, dest], { cwd: dirname(dest), env, stdio: 'pipe' })
  if (process.platform !== 'win32') assert.equal(statSync(dest).mode & 0o077, 0)
}

export async function withAccount({ db, signing, origin, port, signup = false, proxy = false }, run) {
  assert.ok(Number.isInteger(port) && port > 0 && port < 65536)
  const child = spawn(binary('auth'), [], {
    cwd: dirname(db),
    env: {
      ...env,
      WEB_ORIGIN: origin,
      MC_SIGNING_KEY: signing,
      MC_DATABASE: db,
      HOST: '127.0.0.1',
      PORT: String(port),
      ...(signup && { MC_PASSKEY_SIGNUP: '1' }),
      ...(proxy && { MC_TRUST_PROXY: '1' }),
    },
    stdio: ['ignore', 'ignore', 'inherit'],
  })
  await once(child, 'spawn')
  const exit = once(child, 'exit')
  try {
    let ready = false
    for (let i = 0; i < 80; i++) {
      if (child.exitCode !== null || child.signalCode !== null) throw Error('Account server did not start')
      try {
        const health = await fetch('http://127.0.0.1:' + port + '/healthz', {
          signal: AbortSignal.timeout(500),
          redirect: 'error',
        })
        if (health.status === 200 && (await health.json()).ok === true && statSync(db).isFile()) {
          ready = true
          break
        }
      } catch {}
      await wait(80)
    }
    assert.ok(ready, 'Account server did not become healthy')
    if (process.platform !== 'win32') assert.equal(statSync(db).mode & 0o077, 0)
    await run()
    assert.ok(child.exitCode === null && child.signalCode === null, 'Account server exited during the check')
  } finally {
    if (child.exitCode === null && child.signalCode === null) {
      child.kill('SIGTERM')
      const timer = setTimeout(() => child.kill('SIGKILL'), 5000)
      const [code] = await exit
      clearTimeout(timer)
      if (process.platform !== 'win32') assert.equal(code, 0, 'Account server did not shut down cleanly')
    }
  }
}
