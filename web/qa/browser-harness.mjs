// What the real-browser checks share (browser.mjs, browser-cases.mjs): the built page in Chromium or WebKit, the real account server and
// two simulated computers, with the security headers of the real server and every size and colour scheme.
import assert from 'node:assert/strict'
import { existsSync, readFileSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
import * as playwright from 'playwright'
import { startServer } from '../../auth/test/runtime.ts'
import { hosts } from './hosts.mjs'
import { browserLabels } from '../../native/windows/web/src/i18n/browser.ts'
import korean from '../../locales/ko.json' with { type: 'json' }

export const origin = 'https://studio.example.test'
const relay = 'wss://mighty-relay.athens96.workers.dev'
const dist = resolve(import.meta.dirname, '../dist')
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.png': 'image/png', '.svg': 'image/svg+xml', '.txt': 'text/plain' }
const words = browserLabels(korean)
/** What the page says in Korean: a key of the language file, or a name the page uses for one, with its `{…}` filled. */
export function label(name, values = {}) {
  const text = korean[name] ?? words[name]
  assert.ok(text, 'No such text: ' + name)
  return text.replace(/\{(\w+)\}/g, (_, key) => values[key] ?? '{' + key + '}')
}
export const sizes = [
  [1280, 800],
  [1000, 800],
  [841, 800],
  [840, 800],
  [450, 800],
  [360, 740],
]

/** The headers the server sends with every answer, read from the file scripts/deploy-web.sh installs there. */
const headers = Object.fromEntries(
  [...readFileSync(resolve(import.meta.dirname, '../../auth/deploy/vm/nginx-headers.conf'), 'utf8').matchAll(/^add_header (\S+) "(.*)" always;$/gm)]
    .map(([, name, value]) => [name.toLowerCase(), value.replace('{{RELAY}}', relay)])
    .filter(([name]) => name !== 'x-mighty-build'),
)
assert.match(headers['content-security-policy'], /script-src 'self'/)
assert.ok(!JSON.stringify(headers).includes('{{'))

/** The computer's own answer is on screen, not what the browser had of it (MC-546). */
export const live = (page) => page.locator('.frame:not(.away)').waitFor()

/** What the browser stored of computers: how many keys, records and contents, when its newest conversation came, and which `words` can be read in it. */
export const stored = (page, words = []) =>
  page.evaluate(async (words) => {
    if (!(await indexedDB.databases()).some(({ name }) => name === 'mighty-web-cache')) return { keys: 0, entries: 0, bodies: 0, kinds: [], panesAt: 0, readable: [] }
    const db = await new Promise((resolve, reject) => {
      const request = indexedDB.open('mighty-web-cache')
      request.onsuccess = () => resolve(request.result)
      request.onerror = () => reject(request.error)
    })
    const names = ['keys', 'entries', 'bodies']
    const tx = db.transaction(names)
    const [keys, entries, bodies] = await Promise.all(
      names.map((name) => new Promise((done) => (tx.objectStore(name).getAll().onsuccess = ({ target }) => done(target.result)))),
    )
    db.close()
    const text = JSON.stringify(entries) + bodies.map(({ data }) => new TextDecoder().decode(data)).join()
    const { length } = keys
    return { keys: length, entries: entries.length, bodies: bodies.length, kinds: entries.map(({ kind }) => kind), panesAt: Math.max(0, ...entries.map(({ kind, at }) => (kind === 'pane' ? at : 0))), readable: words.filter((word) => text.includes(word)) }
  }, words)

/** Waits until `check` is true of what is stored. */
export async function storedWhen(page, check) {
  for (const end = Date.now() + 15_000; ; await page.waitForTimeout(100)) {
    const now = await stored(page)
    if (check(now)) return now
    assert.ok(Date.now() < end, 'Stored: ' + JSON.stringify(now))
  }
}

/** What a person would see broken: the page scrolls sideways, or a control is cut off or pushed out of the window. */
function layoutProblems() {
  const problems = []
  const wide = document.documentElement.scrollWidth
  if (wide > innerWidth) problems.push(`page is ${wide}px wide in a ${innerWidth}px window`)
  // Only these may scroll or pan sideways: code, tables and the flow view. Anything else that does is a layout too wide for its place.
  const sideways = 'pre, table, .tableWrap, [data-testid="desk-flow"], .sr-only'
  for (const box of document.querySelectorAll('body *')) {
    if (!/auto|scroll/.test(getComputedStyle(box).overflowX) || box.scrollWidth <= box.clientWidth + 1 || !box.checkVisibility()) continue
    if (box.closest(sideways) || box.matches('input, textarea, select')) continue
    problems.push(`${box.tagName.toLowerCase()}.${box.className} holds ${box.scrollWidth}px in ${box.clientWidth}px`)
  }
  // A box smaller than its words lets them run over what is below it.
  for (const box of document.querySelectorAll('button, li, article, section, header, summary')) {
    if (box.closest(sideways) || box.closest('svg') || !box.checkVisibility() || getComputedStyle(box).overflowY !== 'visible') continue
    if (box.clientHeight && box.scrollHeight > box.clientHeight + 2) problems.push(`${box.tagName.toLowerCase()}.${box.className} is ${box.clientHeight}px high for ${box.scrollHeight}px: "${box.textContent.trim().slice(0, 30)}"`)
  }
  for (const control of document.querySelectorAll('button, input, select, textarea, a[href], summary')) {
    if (control.closest(sideways) || !control.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue
    const box = control.getBoundingClientRect()
    if (!box.width || !box.height || (box.left >= -1 && box.right <= innerWidth + 1)) continue
    const name = control.getAttribute('data-testid') ?? control.getAttribute('aria-label') ?? control.textContent?.trim().slice(0, 30)
    problems.push(`${control.tagName.toLowerCase()} "${name}" spans ${Math.round(box.left)}–${Math.round(box.right)} of ${innerWidth}px`)
  }
  // A value nobody gave, shown as if it were words.
  const stray = document.body.innerText.match(/.{0,20}(NaN|undefined|Invalid Date|\[object ).{0,20}/)
  if (stray) problems.push(`says "${stray[0]}"`)
  return problems
}

/** Run in the page: an account with a passkey. The page only signs up with Google (MC-509), so it goes through the page's API. */
async function joinWithPasskey() {
  const call = async (path, body = {}) => {
    const response = await fetch('/api/' + path, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Mighty-Web': '1' },
      body: JSON.stringify(body),
    })
    if (!response.ok) throw new Error(path + ' ' + response.status)
    return response.json()
  }
  const bytes = (text) => Uint8Array.from(atob(text.replaceAll('-', '+').replaceAll('_', '/')), (c) => c.charCodeAt(0))
  const text = (buffer) => btoa(String.fromCharCode(...new Uint8Array(buffer))).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')
  const options = await call('register/options')
  const made = await navigator.credentials.create({
    publicKey: { ...options, challenge: bytes(options.challenge), user: { ...options.user, id: bytes(options.user.id) }, excludeCredentials: [] },
  })
  await call('register', {
    id: made.id,
    rawId: made.id,
    type: made.type,
    clientExtensionResults: {},
    response: { clientDataJSON: text(made.response.clientDataJSON), attestationObject: text(made.response.attestationObject) },
  })
}

/** The simulated computers' network client, as the account server sees it. Browsers get one of their own unless they share it. */
export const hostClient = '203.0.113.1'

export async function start(engine, { shots, admin } = {}) {
  const problems = [] // what the browser itself reported: refused by the security policy, errors, requests to other hosts
  const auth = await startServer(origin, { trustProxy: true, admin })
  const { command, close } = hosts(async ({ route, headers, body }) => {
    assert.match(route, /^\/api\/host\/(challenge|begin|poll|sync|unlink)$/)
    const response = await fetch(auth.url + route, { method: 'POST', headers: [...headers, ['x-real-ip', hostClient]], body, redirect: 'error' })
    return JSON.stringify([response.status, await response.text()])
  })
  let browser
  let clients = 0
  /** The account server allows a client so many calls a minute; one test run makes as many as a day of people. */
  const newClient = () => `198.51.${100 + (++clients >> 8)}.${clients & 255}`
  /** The last calls to the account server, told with a case that fails. */
  const calls = []
  const sockets = new Set()
  /**
   * `deaf`: what the computers say no longer arrives, as when a line drops while a request is on its way. `down`: no computer can be
   * reached. `hold`: what they say waits until `release`, as with a slow one (MC-546).
   */
  const wire = {
    deaf: false,
    down: false,
    held: undefined,
    hold: () => (wire.held = []),
    release() {
      const held = wire.held ?? []
      wire.held = undefined
      for (const say of held) say()
    },
  }
  const opened = []
  const shot = (tab, name) => shots && tab.screenshot({ path: join(shots, `${engine}-${name}.png`) })
  async function stop() {
    // A call still on its way when a tab closes is nobody's: unhandled, it would end the run before a failure is told.
    for (const context of browser?.contexts() ?? []) await context.unrouteAll({ behavior: 'ignoreErrors' })
    await browser?.close()
    await auth.close()
    await close()
  }
  try {
    const machines = await command('loopback-qa')
    // The Chrome for Testing this Mac's checks use; elsewhere the one Playwright installs.
    const chrome = engine === 'chromium' && process.env.MIGHTY_CHROME_FOR_TESTING
    browser = await playwright[engine].launch(chrome && existsSync(chrome) ? { executablePath: chrome } : {})

    /** A new browser with one tab. `net`: its network client, whether the account server is out, and the build the server names. */
    const open = async (locale = 'ko-KR', net = {}) => {
      net.client ??= newClient()
      const context = await browser.newContext({ locale, viewport: { width: 1280, height: 800 }, serviceWorkers: 'block' })
      context.setDefaultTimeout(15_000)
      await context.route('**/*', async (route) => {
        const request = route.request()
        const url = new URL(request.url())
        if (url.origin !== origin) {
          problems.push('request to ' + url.origin)
          return route.abort()
        }
        if (url.pathname.startsWith('/api/')) {
          if (net.out) return route.fulfill({ status: 502, headers, body: '' })
          // WebKit does not show an intercepted request's cookies, so they come from the browser's own jar.
          const cookie = (await context.cookies(origin)).map(({ name, value }) => name + '=' + value).join('; ')
          const sent = { ...(await request.allHeaders()), cookie }
          const answer = await fetch(auth.url + url.pathname, {
            method: request.method(),
            headers: {
                ...Object.fromEntries(Object.entries(sent).filter(([name]) => !name.startsWith(':') && name !== 'content-length' && name !== 'host')),
                'x-real-ip': net.client,
              },
            body: request.postDataBuffer() ?? undefined,
            redirect: 'manual',
          })
          calls.push(`${net.client} ${url.pathname} ${answer.status}, sent ${cookie.replace(/=[^;]*/g, '') || 'no cookie'}`)
          if (calls.length > 12) calls.shift()
          const reply = { ...Object.fromEntries(answer.headers), ...headers }
          for (const name of ['content-length', 'transfer-encoding', 'connection', 'set-cookie']) delete reply[name]
          const cookies = answer.headers.getSetCookie()
          if (cookies.length) reply['set-cookie'] = cookies.join('\n')
          return route.fulfill({ status: answer.status, headers: reply, body: Buffer.from(await answer.arrayBuffer()) })
        }
        const file = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
        assert.match(file, /^(index\.html|assets\/[\w.-]+)$/)
        const known = existsSync(join(dist, file))
        if (!known) problems.push('missing file ' + file)
        return route.fulfill({
          status: known ? 200 : 404,
          headers: { ...headers, ...(net.build && { 'x-mighty-build': net.build }), 'content-type': types[extname(file)] ?? 'application/octet-stream' },
          body: known ? readFileSync(join(dist, file)) : '',
        })
      })
      // The relay's address leads to the test computer's own local relay. The frames are the real ones, end-to-end encrypted.
      await context.routeWebSocket(/.*/, (socket) => {
        const url = new URL(socket.url())
        const machine = machines.find((m) => m.invitation.serverId === url.searchParams.get('serverId'))
        if (url.origin !== relay || url.pathname !== '/ws' || !machine) {
          problems.push('socket to ' + url.origin + url.pathname)
          return void socket.close()
        }
        if (wire.down) return void socket.close()
        const peer = new WebSocket(machine.url + url.pathname + url.search)
        peer.binaryType = 'arraybuffer'
        const waiting = []
        peer.onopen = () => waiting.splice(0).forEach((data) => peer.send(data))
        const say = (data) => wire.deaf || socket.send(typeof data === 'string' ? data : Buffer.from(data))
        peer.onmessage = ({ data }) => (wire.held ? wire.held.push(() => say(data)) : say(data))
        peer.onclose = ({ code, reason }) => {
          sockets.delete(peer)
          void socket.close({ code: code === 1000 || code >= 3000 ? code : 1000, reason }).catch(() => {})
        }
        socket.onMessage((data) => (peer.readyState === WebSocket.OPEN ? peer.send(data) : waiting.push(data)))
        socket.onClose(() => peer.close())
        sockets.add(peer)
        opened.push(machine.invitation.platform)
      })
      // A WebKit screenshot adds a style of its own, which the policy refuses: with --shots that one is not the page's.
      const shotStyle = (what) => shots && engine === 'webkit' && /style-src/.test(what)
      await context.exposeBinding('qaRefused', (_source, what) => shotStyle(what) || problems.push(what))
      await context.addInitScript(() =>
        document.addEventListener('securitypolicyviolation', (event) =>
          window.qaRefused(`security policy refused ${event.violatedDirective}: ${event.blockedURI || event.sourceFile}`),
        ),
      )
      const tab = await context.newPage()
      tab.on('pageerror', (error) => problems.push('page error: ' + error.message))
      // A refused sign-in is an answer the page expects, which browsers also print as an error.
      tab.on('console', (line) => {
        if (line.type() === 'error' && !/Failed to load resource/.test(line.text()) && !shotStyle(line.text())) problems.push('console: ' + line.text())
      })
      return { context, tab }
    }

    /** The page as it stands at every size and in both colour schemes. */
    const everySize = async (step, tab, input = false) => {
      for (const [width, height] of sizes) {
        await tab.setViewportSize({ width, height })
        for (const colorScheme of ['light', 'dark']) {
          await tab.emulateMedia({ colorScheme, reducedMotion: 'reduce' })
          await tab.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))))
          if (shots) await tab.screenshot({ path: join(shots, `${engine}-${step}-${width}-${colorScheme}.png`) })
          assert.deepEqual(await tab.evaluate(layoutProblems), [], `${engine}, ${step}, ${width}px, ${colorScheme}`)
          const shade = await tab.evaluate(() => {
            const [r = 0, g = 0, b = 0] = getComputedStyle(document.documentElement).backgroundColor.match(/[\d.]+/g).map(Number)
            return (r + g + b) / 3
          })
          assert.ok(colorScheme === 'light' ? shade > 160 : shade < 95, `${step}: background ${shade} in ${colorScheme}`)
        }
        // The box to type in and its button stay inside the window, however little of it is left.
        if (input)
          for (const id of ['composer-input', 'composer-primary']) {
            const box = await tab.getByTestId(id).boundingBox()
            assert.ok(box && box.y >= 0 && box.y + box.height <= height, `${step}: ${id} is outside a ${width}×${height} window`)
          }
      }
      await tab.setViewportSize({ width: 1280, height: 800 })
      await tab.emulateMedia({ colorScheme: 'light' })
    }

    /** Signs a new account in on `tab`, which shows the start page then. */
    const signUp = async ({ context, tab }) => {
      await context.credentials.install()
      // The page first asks whether it is signed in, ending with a refresh. Signing up before that ends would let it rotate the
      // new cookies, and the reload that follows would drop them.
      const asked = tab.waitForResponse(origin + '/api/refresh')
      await tab.goto(origin)
      await asked
      await tab.getByRole('button', { name: label('login'), exact: true }).waitFor()
      await tab.evaluate(joinWithPasskey)
    }
    return { engine, version: browser.version(), auth, command, machines, problems, calls, sockets, wire, opened, open, everySize, signUp, newClient, shot, stop }
  } catch (error) {
    await stop().catch(() => {})
    throw error
  }
}
