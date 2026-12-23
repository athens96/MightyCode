// MC-394: looks at the public web service from outside, as .github/workflows/web-watch.yml does every half hour. It reads three public
// answers (/healthz, / and the certificate's end) and sends nothing but the requests. Exit 1 when a person has to act: GitHub then
// mails the repository's owner.
//   node scripts/web/watch.mjs [https://host]
import tls from 'node:tls'
import { pathToFileURL } from 'node:url'

export const CERT_DAYS = 14
const TRIES = 3
const GAP = 60_000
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
export async function watch(origin, { see = look, wait = (ms) => new Promise((r) => setTimeout(r, ms)) } = {}) {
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

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const origin = new URL(process.argv[2] ?? 'https://mightycode.duckdns.org').origin
  const { found, build } = await watch(origin)
  for (const problem of found) console.error(`::error title=Web service::${problem}`)
  if (found.length) process.exitCode = 1
  else console.log(`${origin} is up (build ${build})`)
}
