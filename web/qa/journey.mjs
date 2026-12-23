// Rendered release bundle → account service → real encrypted Rust connections to two temporary hosts.
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'
import { startAccounts } from './account.mjs'
import { productionPage } from './dom.mjs'
import { hosts } from './hosts.mjs'
import { browserLabels } from '../../native/windows/web/src/i18n/browser.ts'
import korean from '../../locales/ko.json' with { type: 'json' }

const { window, document, preload, load } = productionPage('ko-KR')
const { default: events } = await import('@testing-library/user-event')
const user = events.setup({ document, delay: null })
const auth = await startAccounts()
const { command, close } = hosts(auth.host)
const labels = browserLabels(korean)
const label = (name) => labels[name]
const text = () => document.body.textContent
const find = (selector) => document.querySelector(selector)
async function until(step, check) {
  for (let i = 0; i < 500; i++) {
    const result = check()
    if (result) return result
    await wait(15)
  }
  // No HTML dump: forms on the page include temporary account secrets.
  const reason = find('[role=alert] code')?.textContent
  throw Error('Timed out at ' + step + (reason ? ' (' + reason + ')' : ''))
}
async function press(name) {
  const caption = korean[name] ?? label(name)
  const button = await until(name, () =>
    Array.from(document.querySelectorAll('button:enabled')).find(
      (b) => b.textContent.trim() === caption && !b.matches(':disabled'),
    ),
  )
  await user.click(button)
}
try {
  const machines = await command('loopback-qa')
  assert.equal(machines.length, 2)
  const opened = []
  const work = 'second test computer only'
  const draft = 'unsent draft stays local'
  const accounts = globalThis.fetch
  let leaked = false
  globalThis.fetch = (path, args) => {
    const asset = preload(path, args)
    if (asset) return Promise.resolve(asset)
    if (args?.body?.includes(work) || args?.body?.includes(draft)) leaked = true
    return accounts(path, args)
  }
  globalThis.WebSocket = class extends globalThis.WebSocket {
    constructor(destination) {
      const url = new URL(destination)
      assert.equal(url.origin, 'wss://mighty-relay.athens96.workers.dev')
      assert.equal(url.pathname, '/ws')
      assert.deepEqual([...url.searchParams.keys()].sort(), ['connectionId', 'role', 'serverId', 'v'])
      const machine = machines.find((m) => m.invitation.serverId === url.searchParams.get('serverId'))
      assert.ok(machine)
      assert.match(machine.url, /^ws:\/\/127\.0\.0\.1:\d+$/)
      super(machine.url + url.pathname + url.search)
      opened.push(machine.invitation.platform)
    }
  }
  window.PublicKeyCredential = globalThis.PublicKeyCredential
  // The page only signs up with Google now (MC-509): make the older kind of passkey account through the API,
  // then sign out and back in with the page's passkey button.
  const { startRegistration } = await import('@simplewebauthn/browser')
  const call = async (path, body = {}) => {
    const headers = { 'Content-Type': 'application/json', 'X-Mighty-Web': '1' }
    const response = await globalThis.fetch('/api/' + path, {
      method: 'POST',
      credentials: 'same-origin',
      headers,
      body: JSON.stringify(body),
    })
    assert.equal(response.status, 200)
    return response.json()
  }
  await call('register', await startRegistration({ optionsJSON: await call('register/options') }))
  await load()
  await until('passkey account', () => text().includes(label('connectGoogle')))
  await press('signOut')
  await press('login')
  await until('login', () => text().includes(label('account')))
  for (const [index, suffix] of ['', '-pc'].entries()) {
    const request = await command('begin' + suffix)
    // MC-510: the add-a-computer card is open while the account has no computer; open it for the second one.
    if (index === 1) await press('addComputer')
    const field = await until('pair code', () => find('input[name=code]:enabled'))
    await user.type(field, request.code)
    await press('inspect')
    await until('public key comparison', () => text().includes(request.fingerprint))
    assert.ok(!text().includes(request.code))
    await press('confirmLink')
    await until('waiting for host', () => text().includes(label('linked')))
    assert.equal((await command('poll' + suffix)).linked, true)
    if (index === 1) await press('refresh')
    await until('computer appears', () => find('option[value="' + machines[index].invitation.serverId + '"]'))
    // The page opens the computer it just linked, so the app asks to allow this browser (MC-510).
    await until('linked computer opens', () => opened.length === index + 1)
    assert.equal(opened[index], machines[index].invitation.platform)
    await user.click(await until('disconnect', () => find('button[aria-label="' + label('disconnect') + '"]')))
  }
  opened.length = 0
  // A computer reopens the screen it left with its unsent draft (MC-501); neither shows on the other one.
  const select = async (index, expected, kept = '') => {
    const { serverId } = machines[index].invitation
    await user.selectOptions(find('.hosts select'), serverId)
    // The app's own sidebar (MC-524): the requests that wait, then the panes of the workspaces. These hosts have no bots or loops,
    // so it has no tabs.
    await until('computer navigation', () => find('[data-testid=sidebar]'))
    assert.equal(document.querySelectorAll('main.frame nav').length, 1)
    assert.ok(find('[data-testid=sidebar-inbox]').textContent.includes(label('inbox')))
    const pane = await until('workspace window', () => find('[data-testid=sidebar-pane]'))
    assert.equal(find('.hosts select').value, serverId)
    await user.click(pane)
    await until('original conversation', () => find('.transcript')?.textContent.includes(expected))
    const input = await until('input box', () => find('[data-testid=composer-input]'))
    assert.equal(input.value, kept)
    return input
  }
  const first = await select(0, 'darwin')
  await user.type(first, draft)
  const second = await select(1, 'win32')
  assert.ok(!text().includes('darwin') && !text().includes(draft))
  await user.type(second, work)
  await user.click(find('[data-testid=composer-primary]'))
  await until('second host result', () => find('.transcript')?.textContent.includes(work))
  await press('viewRequest')
  await press('permission.allowOnce')
  await until('permission response', () => text().includes(label('sentAnswer')))
  await select(0, 'darwin', draft)
  assert.ok(!text().includes(work))
  await select(1, work)
  assert.deepEqual(opened, ['darwin', 'win32', 'darwin', 'win32'])
  await command('off')
  await until('revocation', () => text().includes(label('revoked')))
  assert.deepEqual(await command('counts'), [
    { actions: 0, answers: 0, marker: false },
    { actions: 1, answers: 1, marker: true },
  ])
  await press('phone.questionnaire.back')
  await press('signOut')
  await until('signed out', () => text().includes(label('login')))
  assert.equal(window.location.href, 'https://studio.example.test/')
  assert.equal(window.history.length, 1)
  assert.equal(localStorage.length + sessionStorage.length, 0)
  assert.equal(leaked, false)
  console.log(
    'Release UI passed: passkey, two account links, host switching, action, approval, reconnect, revocation and logout',
  )
} finally {
  await auth.close()
  window.close()
  await close()
}
