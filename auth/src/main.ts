import { createPrivateKey } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { readGoogleClient } from './google.ts'
import { accountServer, listening } from './server.ts'
import { Store } from './store.ts'

process.umask(0o077)
const { WEB_ORIGIN, MC_SIGNING_KEY, MC_DATABASE, MC_GOOGLE_CLIENT, MC_ADMINS, MC_RELEASE_FILE, MC_BACKUPS } = process.env
if (!WEB_ORIGIN || !MC_SIGNING_KEY || !MC_DATABASE)
  throw new Error('WEB_ORIGIN, MC_SIGNING_KEY and MC_DATABASE are required')
const store = new Store(MC_DATABASE)
const key = createPrivateKey(readFileSync(MC_SIGNING_KEY))
const { host, port, trustProxy } = listening(process.env)
// Google sign-in (MC-509): the OAuth client file from Google Cloud Console and one admin email per line. Without the
// client file Google sign-in answers 503 and only accounts made earlier with a passkey can sign in.
const present = (path: string | undefined) => (path && existsSync(path) ? path : undefined)
const clientFile = present(MC_GOOGLE_CLIENT)
const google = clientFile ? readGoogleClient(readFileSync(clientFile, 'utf8')) : undefined
const adminFile = present(MC_ADMINS)
const admins = adminFile
  ? readFileSync(adminFile, 'utf8')
      .split('\n')
      .map((line) => line.replace(/#.*/, '').trim())
      .filter(Boolean)
  : []
const service = { started: store.now(), releaseFile: MC_RELEASE_FILE, backups: MC_BACKUPS }
// Passkey sign-up stays off in service; only the local checks (runtime-check.mjs) turn it on.
const passkeySignup = process.env.MC_PASSKEY_SIGNUP === '1'
const server = accountServer({ store, origin: WEB_ORIGIN, key, trustProxy, google, admins, service, passkeySignup })
server.listen(port, host)
console.log(`google sign-in ${google ? 'on' : 'off (no client file)'}, ${admins.length} admin(s)`)
for (const name of ['SIGTERM', 'SIGINT']) process.once(name, () => server.close(() => store.db.close()))
