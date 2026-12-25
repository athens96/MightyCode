// MC-532: the built page in real browsers (Chromium and WebKit) → the real account server → two real Rust hosts.
// journey.mjs checks the same path in a DOM without layout; this one checks what only a browser has: layout at desktop and phone
// sizes, both colour schemes, the server's own security headers, stored keys over a reload, and a dropped connection. First one person's
// way through the page, then every screen and what it can do as cases of their own (browser-cases.mjs): one that fails is named, and
// the rest still run. Runs before a release (scripts/release.py preflight), not in CI. New browser contexts only; no profile, account
// or outside host.
//   node web/qa/browser.mjs [chromium|webkit] [--shots <folder>] [--case <part of a name>]
import assert from 'node:assert/strict'
import { mkdirSync, readdirSync, statSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { accountCases, deskCases, runCases } from './browser-cases.mjs'
import { label, live, origin, sizes, start, storedWhen } from './browser-harness.mjs'

const args = process.argv.slice(2)
const option = (name) => {
  const at = args.indexOf(name)
  return at < 0 ? undefined : args.splice(at, 2)[1] ?? ''
}
const folder = option('--shots')
const only = option('--case')
const shots = folder === undefined ? undefined : resolve(folder)
const engines = args.length ? args : ['chromium', 'webkit']
assert.ok(
  engines.every((name) => ['chromium', 'webkit'].includes(name)),
  'Usage: browser.mjs [chromium|webkit] [--shots <folder>] [--case <part of a name>]',
)
assert.ok(only === undefined || Object.keys({ ...deskCases, ...accountCases }).some((name) => name.includes(only)), 'No case is named ' + only)
// The page is checked as it was last built: an older build than its sources would pass or fail for what is no longer there.
const root = resolve(import.meta.dirname, '../..')
const built = statSync(join(root, 'web/dist/index.html'), { throwIfNoEntry: false })?.mtimeMs ?? 0
const newer = ['web/src', 'locales', 'native/windows/web/src'].flatMap((folder) =>
  readdirSync(join(root, folder), { recursive: true, withFileTypes: true })
    .filter((file) => file.isFile() && !/\.test\.tsx?$/.test(file.name) && statSync(join(file.parentPath, file.name)).mtimeMs > built)
    .map((file) => join(file.parentPath, file.name)),
)
assert.deepEqual(newer.slice(0, 3), [], 'Build the page again (in web/): MIGHTY_WEB_BUILD=preflight node_modules/.bin/vite build')
if (shots) mkdirSync(shots, { recursive: true })

async function journey({ engine, version, command, machines, problems, sockets, opened, open, everySize, signUp }, shown) {
  const { context, tab } = await open()
  let page = tab
  shown(page)
  const press = (name) => page.getByRole('button', { name: label(name), exact: true }).click()
  const said = (text) => page.getByText(text).first().waitFor()

  // 01 Sign-in. The page only signs up with Google (MC-509), so the older kind of account is made through its API.
  await page.goto(origin)
  await page.getByRole('button', { name: label('login'), exact: true }).waitFor()
  assert.equal(await page.getByRole('alert').count(), 0, engine + ': the first page opens with an error')
  await everySize('sign-in', page)
  await signUp({ context, tab })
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
    if (!index) await everySize('add-computer', page)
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
    await live(page)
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
  await everySize('workspaces', page)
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
  await everySize('request', page)
  await press('permission.allowOnce')
  await said(label('sentAnswer'))
  assert.equal(await (await talk(0, 'darwin')).inputValue(), draft)
  assert.equal(await page.getByText(work).count(), 0)

  // 06, 07 A dropped connection and a reload both lead back to the same conversation.
  await talk(1, work)
  const links = opened.length
  for (const socket of sockets) socket.close()
  // The conversation stays while there is no link (MC-546).
  await page.getByTestId('away').waitFor()
  assert.ok(await page.locator('.transcript').getByText(work).first().isVisible())
  await press('reconnect')
  await live(page)
  await page.locator('.transcript').getByText(work).first().waitFor()
  assert.equal(opened.length, links + 1)
  await page.reload()
  await said(label('account'))
  await talk(1, work)

  // The computer turns the web off: the page says so and keeps nothing on screen, nor in the browser of that computer (MC-546).
  const both = await storedWhen(page, ({ kinds }) => kinds.filter((kind) => kind === 'pane').length === 2)
  assert.equal(both.keys, 1)
  await command('off')
  await said(label('revoked'))
  await everySize('revoked', page)
  assert.equal(await page.getByText(work).count(), 0)
  await storedWhen(page, ({ kinds }) => kinds.filter((kind) => kind === 'pane').length === 1)
  assert.deepEqual(await command('counts'), [
    { actions: 0, answers: 0, marker: false },
    { actions: 1, answers: 1, marker: true },
  ])
  await press('phone.questionnaire.back')
  await press('signOut')
  await page.getByRole('button', { name: label('login'), exact: true }).waitFor()
  assert.equal(await page.evaluate(() => localStorage.length + sessionStorage.length), 0)
  await storedWhen(page, ({ keys, entries, bodies }) => keys + entries + bodies === 0)
  await context.close()

  // The first page in the other languages, whose words are longer.
  for (const locale of ['en-US', 'ja-JP', 'zh-CN']) {
    const other = await open(locale)
    page = other.tab
    shown(page)
    await page.goto(origin)
    await page.locator('.setup button').first().waitFor()
    assert.ok((await page.locator('html').getAttribute('lang')).startsWith(locale.slice(0, 2)))
    await everySize('sign-in-' + locale.slice(0, 2), page)
    await other.context.close()
  }
  console.log(
    `${engine} ${version} passed: passkey, two computers, action and answer, reconnect, reload, revocation; ` +
      `${sizes.length} sizes in two colour schemes, four languages, the server's security policy`,
  )
}

/** One part of an engine's checks on an account server and two computers of its own. */
async function part(engine, run) {
  const world = await start(engine, { shots, admin: 'admin@example.test' })
  let page
  let failed = true
  try {
    await run(world, (tab) => (page = tab))
    assert.deepEqual([...new Set(world.problems)], [], engine)
    failed = false
  } catch (error) {
    // No HTML dump: forms on the page include temporary account secrets.
    if (world.problems.length) console.error(engine + ' also reported:\n  ' + [...new Set(world.problems)].join('\n  '))
    if (shots) await page?.screenshot({ path: join(shots, engine + '-failed.png') }).catch(() => {})
    throw error
  } finally {
    // What failed first is the news, not what a stopped computer says after it.
    await world.stop().catch((error) => {
      if (!failed) throw error
    })
  }
}

// A step without a time limit of its own must not hold the release checks. A whole run takes about 75 seconds. The browsers and
// servers go with this process.
setTimeout(() => {
  console.error('The browser checks did not end within 6 minutes')
  process.exit(1)
}, 360_000).unref()

const parts = engines.flatMap((engine) => [
  ...(only === undefined ? [part(engine, journey)] : []),
  ...[deskCases, accountCases].map((list) =>
    part(engine, async (world, shown) => {
      const count = await runCases(world, shown, list, only)
      if (count) console.log(`${engine} passed ${count} cases about ${list === deskCases ? 'what a computer has' : 'accounts and the page'}`)
    }),
  ),
])
const failed = (await Promise.allSettled(parts)).filter((result) => result.status === 'rejected')
for (const { reason } of failed) console.error(reason)
process.exitCode = failed.length ? 1 : 0
