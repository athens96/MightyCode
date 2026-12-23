// Read-only smoke checks and a disposable passkey challenge. No credential, task or browser storage.
// The last check uses up this computer's sign-in budget at the account server (20 a minute) for a minute; pass
// `{ rateLimit: false }` to leave it out when verify runs again within the minute.
import assert from 'node:assert/strict'
import { request as plain } from 'node:http'
import { request } from 'node:https'

export async function verify(origin, release, local = {}, { rateLimit = true, legacyNode = false } = {}) {
  const target = new URL(origin)
  assert.equal(target.protocol, 'https:')
  assert.equal(target.origin, origin)
  function read(path, from, extra = {}, body = '{}') {
    return new Promise((resolve, reject) => {
      const headers = { Host: target.host, ...extra }
      if (from)
        Object.assign(headers, {
          'X-Mighty-Web': '1',
          Origin: from,
          'Content-Type': 'application/json',
          'Content-Length': Buffer.byteLength(body),
        })
      const req = request(
        {
          hostname: target.hostname,
          servername: target.hostname,
          port: target.port || 443,
          path,
          method: from ? 'POST' : 'GET',
          headers,
          timeout: 10000,
          ...local,
        },
        (res) => {
          let text = ''
          res.setEncoding('utf8')
          res.on('data', (chunk) => {
            text += chunk
          })
          res.on('end', () => resolve({ code: res.statusCode, headers: res.headers, text }))
        },
      )
      req.on('timeout', () => req.destroy(new Error('timeout')))
      req.on('error', reject)
      req.end(from ? body : undefined)
    })
  }
  const page = await read('/')
  assert.equal(page.code, 200)
  assert.equal(page.headers['x-mighty-build'], release)
  assert.equal(page.headers['cache-control'], 'no-store')
  assert.equal(page.headers['referrer-policy'], 'no-referrer')
  assert.equal(page.headers['x-frame-options'], 'DENY')
  assert.equal(page.headers['x-content-type-options'], 'nosniff')
  assert.equal(page.headers['cross-origin-resource-policy'], 'same-origin')
  assert.match(page.headers['strict-transport-security'], /max-age=31536000/)
  assert.ok(!page.headers['set-cookie'])
  // No server software version in any answer (MC-512), certbot's redirect on port 80 included.
  assert.doesNotMatch(page.headers.server ?? '', /[0-9]/)
  if (!Object.keys(local).length && !target.port) {
    const redirect = await new Promise((resolve, reject) => {
      const req = plain({ hostname: target.hostname, port: 80, path: '/', timeout: 10000 }, (res) => {
        res.resume()
        res.on('end', () => resolve(res))
      })
      req.on('timeout', () => req.destroy(new Error('timeout')))
      req.on('error', reject)
      req.end()
    })
    assert.ok([301, 308].includes(redirect.statusCode), 'port 80 answers ' + redirect.statusCode)
    assert.equal(redirect.headers.location, origin + '/')
    assert.doesNotMatch(redirect.headers.server ?? '', /[0-9]/, 'port 80 shows the server version')
  }
  const policy = page.headers['content-security-policy']
  for (const directive of [
    "default-src 'none'",
    "frame-ancestors 'none'",
    "script-src 'self'",
    "style-src 'self'",
    "connect-src 'self' wss://mighty-relay.athens96.workers.dev",
  ]) {
    assert.ok(
      policy
        ?.split(';')
        .map((d) => d.trim())
        .includes(directive),
      'CSP ' + directive,
    )
  }
  assert.doesNotMatch(policy, /unsafe-inline|unsafe-eval|\*/)
  assert.doesNotMatch(page.text, /unsafe-inline|https?:\/\/|<script[^>]*>\s*\S+\s*<\/script>/)
  const assets = [...page.text.matchAll(/(?:src|href)="(\/assets\/[^"]+)"/g)].map((m) => m[1])
  assert.ok(assets.some((a) => a.endsWith('.js')) && assets.some((a) => a.endsWith('.css')))
  for (const path of assets) {
    assert.match(path, /^\/assets\/[A-Za-z0-9._-]+-[A-Za-z0-9_-]{8,}\.(js|css|png)$/)
    const asset = await read(path)
    assert.equal(asset.code, 200)
    assert.match(asset.headers['cache-control'], /immutable/)
    assert.doesNotMatch(asset.text, /sourceMappingURL=|https?:\/\/[^"' ]*\.map\b/)
  }
  // A first rollback to Node also restores its pre-MC-512 headers and account API.
  if (!legacyNode) {
    for (const path of [assets.find((a) => a.endsWith('.js')), assets.find((a) => a.endsWith('.css'))]) {
      const packed = await read(path, undefined, { 'Accept-Encoding': 'gzip' })
      assert.equal(packed.code, 200)
      assert.equal(packed.headers['content-encoding'], 'gzip', path + ' is not compressed')
      assert.match(packed.headers.vary ?? '', /Accept-Encoding/i)
    }
  }
  for (const path of [
    '/.env',
    '/src/main.tsx',
    '/src/main.rs',
    '/Cargo.toml',
    '/mighty-code-auth',
    '/mighty-code-backup',
    '/api/',
    '/account.sqlite',
    '/signing.pem',
    '/assets/not-published.js.map',
  ]) {
    assert.equal((await read(path)).code, 404)
  }
  const health = await read('/healthz')
  assert.equal(health.code, 200)
  assert.equal(health.headers['cache-control'], 'no-store')
  const { ok, backup } = JSON.parse(health.text)
  assert.equal(ok, true)
  // Servers before MC-394, the Node ones included, do not report their backups.
  assert.ok([undefined, 'ok', 'late', 'none'].includes(backup), 'healthz backup')
  const wrong = await read('/api/login/options', 'https://foreign.invalid')
  assert.equal(wrong.code, 403)
  assert.equal(wrong.headers['cache-control'], 'no-store')
  assert.equal(wrong.headers['access-control-allow-origin'], undefined)
  const options = await read('/api/login/options', origin)
  assert.equal(options.code, 200)
  assert.equal(options.headers['access-control-allow-origin'], origin)
  assert.equal(options.headers['cache-control'], 'no-store')
  assert.equal(JSON.parse(options.text).rpId, target.hostname)
  assert.equal(JSON.parse(options.text).userVerification, 'required')
  if (!legacyNode) {
    // Passkey sign-up is closed in service (MC-509): MC_PASSKEY_SIGNUP=1 in the unit would open it again.
    assert.equal((await read('/api/register/options', origin)).code, 404)
    // A body over 32 KB is refused before the account server, with JSON as the account server answers.
    const large = await read('/api/login/options', origin, {}, JSON.stringify({ pad: 'x'.repeat(40_000) }))
    assert.equal(large.code, 413)
    assert.match(large.headers['content-type'] ?? '', /^application\/json/)
    assert.equal(JSON.parse(large.text).error, 413)
    assert.doesNotMatch(large.text, /nginx|caddy|<html/i)
  }
  const cookie = options.headers['set-cookie']?.[0] ?? ''
  assert.ok(
    cookie.startsWith('__Host-mc-flow=') &&
      ['HttpOnly', 'Secure', 'SameSite=Strict', 'Path=/'].every((k) => cookie.includes(k)),
  )
  // Google's return address (MC-509): a top-level GET that ends in a redirect to the page, never a JSON answer.
  const back = await read('/api/google/callback?error=access_denied')
  assert.equal(back.code, 303)
  assert.match(back.headers.location ?? '', /^\/#signin=(cancelled|failed)$/)
  assert.equal(back.headers['cache-control'], 'no-store')
  // Last: an address the client claims in X-Real-IP or X-Forwarded-For must not escape the sign-in rate limit. A
  // shared nginx with real_ip settings for another site would make every limit and the same-network check spoofable.
  if (rateLimit && !legacyNode) {
    let limited = false
    for (let i = 1; i <= 25 && !limited; i++) {
      const spoof = '198.51.100.' + i
      const answer = await read('/api/login/options', origin, { 'X-Real-IP': spoof, 'X-Forwarded-For': spoof })
      assert.ok(answer.code === 200 || answer.code === 429, 'login/options ' + answer.code)
      limited = answer.code === 429
    }
    assert.ok(limited, 'a claimed X-Real-IP or X-Forwarded-For escaped the sign-in rate limit')
  }
  return assets.sort()
}
if (import.meta.main) {
  const [origin, release, mode, ...extra] = process.argv.slice(2)
  const legacyNode = mode === '--legacy-node'
  if (!origin || !release || (mode !== undefined && !legacyNode) || extra.length)
    throw new Error('Use verify.mjs https://host release [--legacy-node]')
  await verify(origin, release, {}, { legacyNode })
  if (legacyNode) {
    console.log('Node rollback checks passed (HTTPS, port 80, assets, CSP, origin, health, passkey and Google return)')
  } else {
    console.log(
      'HTTPS, port 80, assets, compression, CSP, origin, health, passkey, sign-up, 413, Google return and rate limit checks passed',
    )
    console.log('The rate limit check used up this computer\'s sign-in budget: sign-in answers 429 here for a minute.')
  }
}
