// Read-only smoke checks and a disposable passkey challenge. No credential, task or browser storage.
import assert from 'node:assert/strict'
import { request } from 'node:https'

export async function verify(origin, release, local = {}) {
  const target = new URL(origin)
  assert.equal(target.protocol, 'https:')
  assert.equal(target.origin, origin)
  function read(path, from) {
    return new Promise((resolve, reject) => {
      const headers = { Host: target.host }
      if (from) Object.assign(headers, { 'X-Mighty-Web': '1', Origin: from, 'Content-Type': 'application/json' })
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
      req.end(from ? '{}' : undefined)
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
  for (const path of [
    '/.env',
    '/src/main.tsx',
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
  assert.equal(JSON.parse(health.text).ok, true)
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
  return assets.sort()
}
if (import.meta.main) {
  const [origin, release] = process.argv.slice(2)
  if (!origin || !release) throw new Error('Use verify.mjs https://host release')
  await verify(origin, release)
  console.log('HTTPS, assets, CSP, origin, health, passkey and Google return checks passed')
}
