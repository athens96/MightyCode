// MC-532: the built page in real browsers (Chromium and WebKit) → the real account server → two real Rust hosts.
// journey.mjs checks the same path in a DOM without layout; this one checks what only a browser has: layout at desktop and phone
// sizes, both colour schemes, the server's own security headers, stored keys over a reload, and a dropped connection.
// Runs before a release (scripts/release.py preflight), not in CI. New browser contexts only; no profile, account or outside host.
//   node web/qa/browser.mjs [chromium|webkit] [--shots <folder>]
import assert from 'node:assert/strict'
import { existsSync, mkdirSync, readFileSync } from 'node:fs'
import { extname, join, resolve } from 'node:path'
import * as playwright from 'playwright'
import { startServer } from '../../auth/test/runtime.ts'
import { hosts } from './hosts.mjs'
import { browserLabels } from '../../native/windows/web/src/i18n/browser.ts'
import korean from '../../locales/ko.json' with { type: 'json' }

const args = process.argv.slice(2)
const shotsAt = args.indexOf('--shots')
const shots = shotsAt < 0 ? undefined : resolve(args.splice(shotsAt, 2)[1] ?? '')
const engines = args.length ? args : ['chromium', 'webkit']
assert.ok(engines.every((name) => ['chromium', 'webkit'].includes(name)), 'Usage: browser.mjs [chromium|webkit] [--shots <folder>]')
if (shots) mkdirSync(shots, { recursive: true })

const origin = 'https://studio.example.test'
const relay = 'wss://mighty-relay.athens96.workers.dev'
const dist = resolve(import.meta.dirname, '../dist')
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.png': 'image/png', '.svg': 'image/svg+xml', '.txt': 'text/plain' }
const label = (name) => korean[name] ?? browserLabels(korean)[name]
const sizes = [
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

/** What a person would see broken: the page scrolls sideways, or a control is cut off or pushed out of the window. */
function layoutProblems() {
  const problems = []
  const wide = document.documentElement.scrollWidth
  if (wide > innerWidth) problems.push(`page is ${wide}px wide in a ${innerWidth}px window`)
  // Only these may scroll or pan sideways: code, tables and the flow view. Anything else that does is a layout too wide for its place.
  const sideways = 'pre, table, .tableWrap, .desk-flow, .sr-only'
  for (const box of document.querySelectorAll('body *')) {
    if (!/auto|scroll/.test(getComputedStyle(box).overflowX) || box.scrollWidth <= box.clientWidth + 1 || !box.checkVisibility()) continue
    if (box.closest(sideways) || box.matches('input, textarea, select')) continue
    problems.push(`${box.tagName.toLowerCase()}.${box.className} holds ${box.scrollWidth}px in ${box.clientWidth}px`)
  }
  for (const control of document.querySelectorAll('button, input, select, textarea, a[href], summary')) {
    if (control.closest(sideways) || !control.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue
    const box = control.getBoundingClientRect()
    if (!box.width || !box.height || (box.left >= -1 && box.right <= innerWidth + 1)) continue
    const name = control.getAttribute('data-testid') ?? control.getAttribute('aria-label') ?? control.textContent?.trim().slice(0, 30)
    problems.push(`${control.tagName.toLowerCase()} "${name}" spans ${Math.round(box.left)}–${Math.round(box.right)} of ${innerWidth}px`)
  }
  return problems
}

async function journey(engine) {
  const problems = [] // what the browser itself reported: refused by the security policy, errors, requests to other hosts
  const auth = await startServer(origin)
  const { command, close } = hosts(async ({ route, headers, body }) => {
    assert.match(route, /^\/api\/host\/(challenge|begin|poll|sync|unlink)$/)
    const response = await fetch(auth.url + route, { method: 'POST', headers, body, redirect: 'error' })
    return JSON.stringify([response.status, await response.text()])
  })
  let browser
  let page
  try {
    const machines = await command('loopback-qa')
    // The Chrome for Testing this Mac's checks use; elsewhere the one Playwright installs.
    const chrome = engine === 'chromium' && process.env.MIGHTY_CHROME_FOR_TESTING
    browser = await playwright[engine].launch(chrome && existsSync(chrome) ? { executablePath: chrome } : {})
    const sockets = new Set()
    const opened = []

    const open = async (locale) => {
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
          // WebKit does not show an intercepted request's cookies, so they come from the browser's own jar.
          const cookie = (await context.cookies(origin)).map(({ name, value }) => name + '=' + value).join('; ')
          const sent = { ...(await request.allHeaders()), cookie }
          const answer = await fetch(auth.url + url.pathname, {
            method: request.method(),
            headers: Object.fromEntries(Object.entries(sent).filter(([name]) => !name.startsWith(':') && name !== 'content-length' && name !== 'host')),
            body: request.postDataBuffer() ?? undefined,
            redirect: 'manual',
          })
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
          headers: { ...headers, 'content-type': types[extname(file)] ?? 'application/octet-stream' },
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
        const peer = new WebSocket(machine.url + url.pathname + url.search)
        peer.binaryType = 'arraybuffer'
        const waiting = []
        peer.onopen = () => waiting.splice(0).forEach((data) => peer.send(data))
        peer.onmessage = ({ data }) => socket.send(typeof data === 'string' ? data : Buffer.from(data))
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
    const everySize = async (step, tab = page, input = false) => {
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

    const { context, tab } = await open('ko-KR')
    page = tab
    const press = (name) => page.getByRole('button', { name: label(name), exact: true }).click()
    const said = (text) => page.getByText(text).first().waitFor()

    // 01 Sign-in. The page only signs up with Google (MC-509), so the older kind of account is made through its API.
    await context.credentials.install()
    await page.goto(origin)
    await page.getByRole('button', { name: label('login'), exact: true }).waitFor()
    assert.equal(await page.getByRole('alert').count(), 0, engine + ': the first page opens with an error')
    await everySize('sign-in')
    await page.evaluate(async () => {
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
    })
    await context.clearCookies()
    await page.reload()
    await press('login')
    await said(label('account'))

    // 01 Two computers join the account; the page opens each once it is linked.
    for (const [index, suffix] of ['', '-pc'].entries()) {
      const request = await command('begin' + suffix)
      if (index) await press('addComputer')
      await page.locator('.codeWay summary').click()
      await page.locator('input[name=code]').fill(request.code)
      await press('inspect')
      await said(request.fingerprint)
      if (!index) await everySize('add-computer')
      await press('confirmLink')
      await said(label('linked'))
      assert.equal((await command('poll' + suffix)).linked, true)
      if (index) await press('refresh')
      await page.getByTestId('sidebar').waitFor()
      assert.equal(await page.locator('.hosts select').inputValue(), machines[index].invitation.serverId)
      await press('disconnect')
    }

    // 02 Each computer keeps its own conversation and unsent text.
    const select = async (index) => {
      await page.locator('.hosts select').selectOption(machines[index].invitation.serverId)
      await page.getByTestId('sidebar-pane').first().waitFor()
    }
    const talk = async (index, expected) => {
      await select(index)
      if (!(await page.getByTestId('composer-input').isVisible())) await page.getByTestId('sidebar-pane').first().click()
      await page.locator('.transcript').getByText(expected).first().waitFor()
      return page.getByTestId('composer-input')
    }
    const draft = '보내지 않은 글'
    const work = 'second test computer only'
    await select(0)
    await everySize('workspaces')
    await (await talk(0, 'darwin')).fill(draft)
    await everySize('conversation', page, true)

    // The menu folds away and comes back, and the conversation gets its room.
    const width = async () => (await page.locator('.conversation').boundingBox()).width
    const before = await width()
    await press('collapseMenu')
    await page.locator('#sidebar').waitFor({ state: 'hidden' })
    assert.ok((await width()) > before + 100, 'The conversation did not take the folded menu’s room')
    await press('expandMenu')
    await page.locator('#sidebar').waitFor()

    // 05 A request on the second computer, and its answer. Only that computer acts.
    const second = await talk(1, 'win32')
    assert.equal(await second.inputValue(), '')
    await second.fill(work)
    await page.getByTestId('composer-primary').click()
    await page.locator('.transcript').getByText(work).first().waitFor()
    await press('viewRequest')
    await everySize('request')
    await press('permission.allowOnce')
    await said(label('sentAnswer'))
    assert.equal(await (await talk(0, 'darwin')).inputValue(), draft)
    assert.equal(await page.getByText(work).count(), 0)

    // 06, 07 A dropped connection and a reload both lead back to the same conversation.
    await talk(1, work)
    const links = opened.length
    for (const socket of sockets) socket.close()
    await press('reconnect')
    await page.locator('.transcript').getByText(work).first().waitFor()
    assert.equal(opened.length, links + 1)
    await page.reload()
    await said(label('account'))
    await talk(1, work)

    // The computer turns the web off: the page says so and keeps nothing on screen.
    await command('off')
    await said(label('revoked'))
    await everySize('revoked')
    assert.equal(await page.getByText(work).count(), 0)
    assert.deepEqual(await command('counts'), [
      { actions: 0, answers: 0, marker: false },
      { actions: 1, answers: 1, marker: true },
    ])
    await press('phone.questionnaire.back')
    await press('signOut')
    await page.getByRole('button', { name: label('login'), exact: true }).waitFor()
    assert.equal(await page.evaluate(() => localStorage.length + sessionStorage.length), 0)
    await context.close()

    // The first page in the other languages, whose words are longer.
    for (const locale of ['en-US', 'ja-JP', 'zh-CN']) {
      const other = await open(locale)
      page = other.tab
      await page.goto(origin)
      await page.locator('.setup button').first().waitFor()
      assert.ok((await page.locator('html').getAttribute('lang')).startsWith(locale.slice(0, 2)))
      await everySize('sign-in-' + locale.slice(0, 2))
      await other.context.close()
    }
    assert.deepEqual([...new Set(problems)], [], engine)
    console.log(
      `${engine} ${browser.version()} passed: passkey, two computers, action and answer, reconnect, reload, revocation; ` +
        `${sizes.length} sizes in two colour schemes, four languages, the server's security policy`,
    )
  } catch (error) {
    // No HTML dump: forms on the page include temporary account secrets.
    if (problems.length) console.error(engine + ' also reported:\n  ' + [...new Set(problems)].join('\n  '))
    if (shots) await page?.screenshot({ path: join(shots, engine + '-failed.png') }).catch(() => {})
    throw error
  } finally {
    await browser?.close()
    await auth.close()
    await close()
  }
}

for (const engine of engines) await journey(engine)
