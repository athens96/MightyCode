// Drive the same executable as the VM. Never inherit an operator's database, key or Google configuration.
import { createHash, randomBytes } from 'node:crypto'
import { once } from 'node:events'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { launch } from './service.ts'
import { signingPair } from './passkey.ts'

export const random = () => randomBytes(32).toString('base64url')
export const digest = (value: string | Buffer) => createHash('sha256').update(value).digest('base64url')

async function localPort() {
  const socket = createServer()
  socket.listen(0, '127.0.0.1')
  await once(socket, 'listening')
  const address = socket.address()
  await new Promise<void>((resolve, reject) => socket.close((err) => (err ? reject(err) : resolve())))
  if (!address || typeof address === 'string') throw new Error('No test port')
  return address.port
}

export async function startServer(
  origin: string,
  { trustProxy = false, passkeySignup = true, database = '', admin = '' } = {},
) {
  const port = await localPort()
  const signing = signingPair()
  const dir = mkdtempSync(join(tmpdir(), 'mighty-account-'))
  const key = join(dir, 'key.pem')
  const file = database || join(dir, 'account.sqlite')
  let stop: (() => Promise<void>) | undefined
  let connection: DatabaseSync | undefined
  async function close() {
    try {
      connection?.close()
      await stop?.()
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  }
  try {
    writeFileSync(key, signing.privateKey.export({ type: 'pkcs8', format: 'pem' }), { mode: 0o600 })
    const admins = admin && join(dir, 'admins')
    if (admins) writeFileSync(admins, admin + '\n', { mode: 0o600 })
    const server = await launch({ origin, port, db: file, signing: key, proxy: trustProxy, signup: passkeySignup, admins })
    stop = server.stop
    connection = new DatabaseSync(file)
    connection.exec('PRAGMA busy_timeout=3000')
    return { url: server.url, signing, db: connection, close }
  } catch (err) {
    await close().catch(() => {})
    throw err
  }
}
