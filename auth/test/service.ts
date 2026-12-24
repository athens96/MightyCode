// Local tests only. Both the deployment checks and the client tests drive the compiled binaries.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { statSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'

const directory = resolve(process.env.CANDIDATE_AUTH || join(import.meta.dirname, '../target/debug'))
export function binary(name: 'auth' | 'backup') {
  return join(directory, 'mighty-code-' + name + (process.platform === 'win32' ? '.exe' : ''))
}

interface Settings {
  origin: string
  port: number
  db: string
  signing: string
  proxy?: boolean
  signup?: boolean
  admins?: string
}

export async function launch({ origin, port, db, signing, proxy, signup, admins }: Settings) {
  assert.ok(Number.isInteger(port) && port > 0 && port < 65536)
  const url = 'http://127.0.0.1:' + port
  const child = spawn(binary('auth'), [], {
    cwd: dirname(db),
    env: {
      PATH: process.env.PATH,
      WEB_ORIGIN: origin,
      MC_DATABASE: db,
      MC_SIGNING_KEY: signing,
      HOST: '127.0.0.1',
      PORT: String(port),
      ...(signup && { MC_PASSKEY_SIGNUP: '1' }),
      ...(proxy && { MC_TRUST_PROXY: '1' }),
      ...(admins && { MC_ADMINS: admins }),
    },
    stdio: ['ignore', 'pipe', 'inherit'],
  })
  const exited = new Promise<number | null>((resolve) => child.once('close', resolve))
  async function stop() {
    const running = child.exitCode === null && child.signalCode === null
    if (running) child.kill('SIGTERM')
    const timer = setTimeout(() => child.kill('SIGKILL'), 30_000).unref()
    const code = await exited
    clearTimeout(timer)
    assert.ok(running, 'Account server exited before shutdown')
    if (process.platform !== 'win32') assert.equal(code, 0, 'Account server did not shut down cleanly')
  }
  try {
    // Wait for our process to bind before sending even a health request to a reused port.
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('Account server startup timed out')), 15_000).unref()
      child.once('error', reject)
      child.once('close', () => {
        clearTimeout(timer)
        reject(new Error('Account server failed to start'))
      })
      child.stdout.once('data', () => {
        clearTimeout(timer)
        resolve()
      })
    })
    const health = await fetch(url + '/healthz', { signal: AbortSignal.timeout(5000), redirect: 'error' })
    assert.equal(health.status, 200)
    assert.deepEqual(await health.json(), { ok: true, backup: 'none' })
    if (process.platform !== 'win32') assert.equal(statSync(db).mode & 0o077, 0)
    return { url, stop }
  } catch (err) {
    await stop().catch(() => {})
    throw err
  }
}
