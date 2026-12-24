// MC-394: looks at the public web service from outside, as .github/workflows/web-watch.yml does. It reads three public
// answers (/healthz, / and the certificate's end) and sends nothing but the requests. Exit 1 when a person has to act: GitHub then
// mails the repository's owner.
//   node scripts/web/watch.mjs [https://host] [--minutes N]
// With --minutes it looks again every ten minutes until N minutes have passed, and ends at the first outage (MC-530).
import tls from 'node:tls'
import { pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'

export const CERT_DAYS = 14
const TRIES = 3
const GAP = 60_000
const EVERY = 10 * 60_000
const TIMEOUT = 15_000

/** What is wrong with one look at the service; empty when nothing is. */
export function problems({ health, build, certificateEnds, now }) {
  const found = []
  if (health?.ok !== true) found.push('/healthz did not answer {"ok":true}')
  // A server from before MC-394, or one rolled back to it, says nothing about backups: that is not a late backup.
  if (health?.backup === 'late') found.push('the newest account backup is older than a day')
  if (health?.backup === 'none') found.push('there is no account backup')
  if (!/^[0-9a-f]{12}$/.test(build ?? '')) found.push('the page does not name its build')
  const days = Math.floor((certificateEnds - now) / 86_400_000)
  if (!(days >= CERT_DAYS)) found.push(`the certificate ends in ${days} days`)
  return found
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

const certificateEnds = (host) =>
  new Promise((resolve, reject) => {
    const socket = tls.connect({ host, port: 443, servername: host, timeout: TIMEOUT }, () => {
      const end = Date.parse(socket.getPeerCertificate().valid_to)
      socket.destroy()
      resolve(end)
    })
    socket.on('timeout', () => socket.destroy(new Error('TLS timed out')))
    socket.on('error', reject)
  })

async function look(origin) {
  const get = async (path) => {
    const reply = await fetch(origin + path, { redirect: 'error', signal: AbortSignal.timeout(TIMEOUT) })
    if (reply.status !== 200) throw new Error(`${path} answered ${reply.status}`)
    return reply
  }
  const [health, page, ends] = await Promise.all([
    get('/healthz').then((r) => r.json()),
    get('/').then(async (r) => (await r.arrayBuffer(), r)),
    certificateEnds(new URL(origin).hostname),
  ])
  return { health, build: page.headers.get('x-mighty-build'), certificateEnds: ends, now: Date.now() }
}

/** Looks up to three times, a minute apart: one lost request is not an outage. */
export async function watch(origin, { see = look, wait = sleep } = {}) {
  let found
  for (let turn = 1; turn <= TRIES; turn++) {
    try {
      const seen = await see(origin)
      found = problems(seen)
      if (!found.length) return { found, build: seen.build }
    } catch (error) {
      found = [`the service could not be read: ${error.cause?.code ?? error.message}`]
    }
    if (turn < TRIES) await wait(GAP)
  }
  return { found }
}

/** Looks every ten minutes until `minutes` have passed, at least once. Ends at the first look that found a problem. */
export async function keepWatch(origin, minutes, { see = look, wait = sleep, clock = Date.now, seen = () => {} } = {}) {
  const end = clock() + minutes * 60_000
  for (;;) {
    const start = clock()
    const result = await watch(origin, { see, wait })
    if (result.found.length) return result
    seen(result)
    const next = Math.max(start + EVERY, clock())
    if (next > end) return result
    await wait(next - clock())
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const { values, positionals } = parseArgs({ allowPositionals: true, options: { minutes: { type: 'string', default: '0' } } })
  const minutes = Number(values.minutes)
  if (!(minutes >= 0 && minutes <= 350)) throw new Error('--minutes takes 0 to 350')
  const origin = new URL(positionals[0] ?? 'https://mightycode.duckdns.org').origin
  const { found } = await keepWatch(origin, minutes, {
    seen: ({ build }) => console.log(`${new Date().toISOString()} ${origin} is up (build ${build})`),
  })
  for (const problem of found) console.error(`::error title=Web service::${problem}`)
  if (found.length) process.exitCode = 1
}
