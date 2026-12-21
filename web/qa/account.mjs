// Test process only. An ephemeral SQLite store, a software authenticator and
// in-memory cookies keep the test independent of any browser or OS accounts.
import assert from 'node:assert/strict'
import { once } from 'node:events'
import { IDBFactory } from 'fake-indexeddb'
import { accountServer } from '../../auth/src/server.ts'
import { Store } from '../../auth/src/store.ts'
import { authenticator, signingPair } from '../../auth/test/passkey.ts'

const origin = 'https://studio.example.test'
const encoded = (buffer) => Buffer.from(buffer).toString('base64url')
const raw = (text) => new Uint8Array(Buffer.from(text, 'base64url')).buffer
function credential(credential) {
  return {
    id: credential.id,
    rawId: raw(credential.rawId),
    type: 'public-key',
    getClientExtensionResults() {
      return {}
    },
    response: Object.fromEntries(Object.entries(credential.response).map(([k, v]) => [k, raw(v)])),
  }
}

export async function startAccounts() {
  const store = new Store(':memory:')
  const key = signingPair().privateKey
  // The QA journeys make their account with a software passkey; the service itself signs in with Google (MC-509).
  const auth = accountServer({ store, origin, key, passkeySignup: true })
  auth.listen(0, '127.0.0.1')
  await once(auth, 'listening')
  const url = 'http://127.0.0.1:' + auth.address().port
  const passkey = authenticator(origin)
  let counter = 0
  const jar = new Map()
  const send = globalThis.fetch
  globalThis.indexedDB = new IDBFactory()
  globalThis.location = new URL(origin)
  globalThis.PublicKeyCredential = class {}
  if (!navigator.locks) Object.defineProperty(navigator, 'locks', { value: { request: (_name, fn) => fn() } })
  Object.defineProperty(navigator, 'credentials', {
    value: {
      async create({ publicKey: p }) {
        assert.equal(p.authenticatorSelection.userVerification, 'required')
        return credential(
          passkey.register({ ...p, user: { ...p.user, id: encoded(p.user.id) }, challenge: encoded(p.challenge) }),
        )
      },
      async get({ publicKey: p }) {
        assert.equal(p.userVerification, 'required')
        return credential(passkey.login({ challenge: encoded(p.challenge) }, ++counter))
      },
    },
  })
  let offline = false
  globalThis.fetch = async (path, args) => {
    if (offline) throw new TypeError()
    assert.match(path, /^\/api\/[a-z/]+$/)
    assert.equal(args.credentials, 'same-origin')
    const headers = { ...args.headers, Origin: origin, Cookie: [...jar].map(([k, v]) => k + '=' + v).join('; ') }
    const response = await send(url + path, { ...args, mode: 'cors', headers })
    for (const entry of response.headers.getSetCookie()) {
      const [key, value] = entry.split(';')[0].split('=')
      if (value) jar.set(key, value)
      else jar.delete(key)
    }
    return response
  }
  return {
    async host({ route, headers, body }) {
      assert.match(route, /^\/api\/host\/(challenge|begin|poll|sync|unlink)$/)
      const response = await send(url + route, { method: 'POST', headers, body, redirect: 'error' })
      return JSON.stringify([response.status, await response.text()])
    },
    outage(on) {
      offline = on
    },
    close() {
      globalThis.fetch = send
      auth.closeAllConnections()
      auth.close()
      store.db.close()
    },
  }
}
