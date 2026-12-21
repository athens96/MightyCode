// Shared by the disposable local checks. Never inherit production credentials or bind a public interface.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { generateKeyPairSync } from 'node:crypto'
import { statSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { binary, launch } from '../../test/service.ts'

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

export async function withAccount(settings, run) {
  const { stop } = await launch(settings)
  try {
    await run()
  } finally {
    await stop()
  }
}
