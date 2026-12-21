// Uses only loopback. No trust store changes, real passkeys, DNS lookups, external hosts or OCI access.
import assert from 'node:assert/strict'
import { generateKeyPairSync } from 'node:crypto'
import { execFileSync, spawn } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync, rmSync, symlinkSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
import { once } from 'node:events'
import { accountServer } from '../../src/server.ts'
import { Store } from '../../src/store.ts'
import { verify } from './verify.mjs'

const port = Number(process.env.PORT || 4256),
  backend = Number(process.env.MIGHTY_PORT || 41010)
const home = mkdtempSync(join(tmpdir(), 'mc-web-'))
const host = 'web.example.test:' + port,
  origin = 'https://' + host
const store = new Store(join(home, 'account.sqlite'))
const server = accountServer({
  store,
  origin,
  key: generateKeyPairSync('ec', { namedCurve: 'prime256v1' }).privateKey,
  behindCaddy: true,
})
const current = resolve(process.env.CANDIDATE_WEB || join(import.meta.dirname, '../../../web/dist'))
const previous = process.env.PREVIOUS_WEB
const caddy = process.env.CADDY || 'caddy'

async function check(release, folder, last) {
  symlinkSync(resolve(folder), join(home, release), 'dir')
  const env = { ...process.env, XDG_DATA_HOME: home, XDG_CONFIG_HOME: home, WEB_HOST: host, RELEASE: release }
  const proxy = spawn(caddy, ['run', '--config', 'Caddyfile'], { env, cwd: home, stdio: 'ignore' })
  await once(proxy, 'spawn')
  try {
    const local = { hostname: '127.0.0.1', ca: readFileSync(join(home, 'cert.pem')), agent: false }
    for (let retry = 0; ; retry++) {
      if (proxy.exitCode !== null) throw new Error('Caddy did not start')
      try {
        const assets = await verify(origin, release, local, { rateLimit: last })
        console.log(release, 'HTTPS, origin, cookies, cache, CSP and account server passed')
        return assets
      } catch (error) {
        if (error.code !== 'ECONNREFUSED' || retry === 30) throw error
        await wait(100)
      }
    }
  } finally {
    if (proxy.exitCode === null) {
      const end = once(proxy, 'exit')
      proxy.kill('SIGTERM')
      await end
    }
  }
}
try {
  const config = readFileSync(join(import.meta.dirname, 'Caddyfile'), 'utf8')
    .replace('admin off', 'admin off\n\tauto_https disable_redirects\n\tskip_install_trust')
    .replace('root * /srv', 'bind 127.0.0.1\n\ttls cert.pem key.pem\n\troot * ./{$RELEASE}')
    .replace('auth:8080', '127.0.0.1:' + backend)
  writeFileSync(join(home, 'Caddyfile'), config)
  writeFileSync(
    join(home, 'openssl.cnf'),
    '[req]\ndistinguished_name=dn\nx509_extensions=ext\n[dn]\n[ext]\nsubjectAltName=DNS:web.example.test\n',
  )
  execFileSync(
    'openssl',
    [
      'req',
      '-x509',
      '-nodes',
      '-newkey',
      'rsa:2048',
      '-days',
      '1',
      '-subj',
      '/CN=web.example.test',
      '-config',
      'openssl.cnf',
      '-out',
      'cert.pem',
      '-keyout',
      'key.pem',
    ],
    { cwd: home, stdio: 'pipe' },
  )
  server.listen(backend, '127.0.0.1')
  await once(server, 'listening')
  const assets = await check('candidate', current, !previous)
  if (previous) {
    assert.notDeepEqual(await check('rollback', previous, false), assets, 'Expected a different web build')
    assert.deepEqual(await check('restored', current, true), assets, 'Expected to return to the same candidate')
    console.log('Web rollback and recovery passed with the same account server')
  }
} finally {
  if (server.listening) {
    server.close()
    server.closeAllConnections()
  }
  store.db.close()
  rmSync(home, { recursive: true, force: true })
}
