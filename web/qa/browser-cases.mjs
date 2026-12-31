// MC-532: every screen of the web page and what it can do, as cases of their own in a real browser. Each sets what the simulated computer
// has (`fixture`, native/tauri/crates/mighty-remote/examples/web_qa/fixture.rs), uses the page as a person would, and checks both what the
// page shows and what the computer was asked. A case leaves nothing the next one relies on.
import assert from 'node:assert/strict'
import { hostClient, label, live, origin, stored, storedWhen } from './browser-harness.mjs'

const at = (minutes) => new Date(Date.now() + minutes * 60_000).toISOString()
const entry = (id, kind, text, minutes = -5) => ({ id, kind, text, timestamp: at(minutes) })
const pane = (id, title, more = {}) => ({
  id, title, workspaceId: 'w', provider: 'claude', kind: 'claude', status: 'completed', createdAt: at(-60), updatedAt: at(-5),
  logs: [entry(id + '-in', 'user', 'First request'), entry(id + '-out', 'assistant', 'First answer', -4)],
  ...more,
})
const scope = { workspaces: ['w'], bots: [], read: true, execute: true, respond: true }
/** A computer with one workspace and one finished window. A case names only what differs. */
const quiet = {
  workspaces: [{ id: 'w', name: 'Atlas' }], sessions: [pane('one', 'Login fix')], running: [], permissions: [], queued: {}, settings: {},
  capabilities: ['bots', 'loops', 'loopControl'], agents: ['claude', 'codex'], changes: [], flow: false,
  bots: { bots: [], approvals: [], reports: [], paused: false, timeZone: 'UTC+09:00' }, loops: { enabled: true, loops: [] }, rounds: null, scope,
}
const long = 'Averyveryverylongwordwithoutanyspaces'.repeat(6)

// ---- what a computer has ----
const flowPane = () =>
  pane('flow', 'Login fix', {
    status: 'running',
    graphRuns: [
      {
        id: 'r1', input: 'Find where the login fails', status: 'completed', provider: 'claude', finalOutput: 'The token check compares the wrong field.',
        rootEntries: [{ ...entry('r1-read', 'output', '', -9), activity: { id: 't-read', provider: 'claude', kind: 'read', state: 'completed', toolName: 'Read', summary: 'src/login.ts' } }],
        agents: [{ id: 'explore', title: 'Find the login code', input: 'Find the code that handles login', status: 'completed', identity: { type: 'Explore' }, entries: [entry('explore-answer', 'assistant', 'src/login.ts handles it.', -9)] }],
        resultEntries: [entry('r1-answer', 'assistant', 'The token check compares the wrong field.', -8)],
      },
      {
        id: 'r2', input: 'Fix it and add a test', status: 'running', provider: 'claude', agents: [], resultEntries: [],
        rootEntries: [{ ...entry('r2-edit', 'output', '', -2), activity: { id: 't-edit', provider: 'claude', kind: 'edit', state: 'running', toolName: 'Edit', summary: 'src/login.ts' } }],
      },
    ],
  })
const question = (id, questions) => ({ id, pane: 'one', tool: 'AskUserQuestion', summary: 'question', input: { questions } })
const choice = (header, text, multiSelect = false) => ({
  header, question: text, multiSelect, options: [{ label: 'Postgres', description: 'A server' }, { label: 'SQLite', description: 'One file' }],
})
const job = (name, more = {}) => ({ key: 'w:app:s:' + name, name, enabled: true, own: true, runnable: true, next: at(600), ...more })
/** `approval`: a decision is taken once for its id, so each case has its own. */
const bots = (approval = 'approval') => ({
  timeZone: 'UTC+09:00',
  paused: false,
  bots: [
    { id: 's1', handle: '봄', kind: 'independent', state: 'idle', asleep: false, schedules: [job('daily'), job('weekly')] },
    { id: 's2', handle: 'dev', kind: 'workspace', workspace: 'Atlas', state: 'idle', asleep: false, schedules: [] },
  ],
  approvals: [{ id: approval, paneId: 's1', handle: '봄', rule: 'issue', type: 'pr', subject: 'PR 5', what: 'check commit', at: at(-3) }],
  reports: [{ id: 'r', handle: '봄', pane: 's1', at: at(-30), status: 'failed', summary: 'The weekly check failed', items: [], runId: 'run-3' }],
})
const botPanes = () => [
  pane('s1', 'Spring', { graphRuns: [{ id: 'run-3', input: 'Run the weekly check', status: 'completed', provider: 'claude', agents: [], rootEntries: [], finalOutput: 'Check 3 failed', resultEntries: [entry('run-3-a', 'assistant', 'Check 3 failed', -30)] }] }),
  pane('s2', 'Developer'),
]
const criteria = (status) => [{ id: 'c1', text: 'App checks', status, level: 'L2' }, { id: 'c2', text: 'Type checks', status, level: 'L1' }]
const guard = { protectedFiles: 3, touched: [], testsAtStart: 10, testsNow: 12, skipsAdded: 0, flags: [] }
const loop = (more = {}) => ({
  id: 'loop', workspaceId: 'w', paneId: 'one', title: 'Sync', goal: 'Make the sync pass its checks', limits: { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 },
  criteria: criteria('pending'), state: 'running', phase: 'verify', startedAt: at(-25), costUsd: 0.3, workspace: 'Atlas',
  iterations: [{ runId: 'run', n: 1, outcome: 'failed', startedAt: at(-20), failed: ['c1'], changedFiles: 1, added: 10, removed: 1 }],
  ...more,
})
const rounds = {
  rounds: {
    run: {
      runId: 'run', asked: 'Verify locally', said: [{ text: 'Analyzed' }], plan: [], answer: 'Found a problem', files: [{ path: 'src/main.ts', status: 'M' }],
      more: 0, checks: [{ id: 'c1', passed: false, summary: '2 tests failed', durationMs: 30 }], live: false,
    },
  },
}
/** What an app that takes a loop's improvement from a browser says it can do (MC-578). */
const improving = [...quiet.capabilities, 'loopImprove']
const withLoops = (...list) => ({ loops: { enabled: true, loops: list }, rounds })

// ---- what a case works with ----
/** The controls of `page`, by what a person reads. */
function hands(page) {
  const button = (name, within = page) => within.getByRole('button', { name: label(name), exact: true })
  const said = (text, within = page) => within.getByText(text).first().waitFor()
  return {
    button, said,
    id: (name) => page.getByTestId(name),
    press: (name, within) => button(name, within).click(),
    says: (name, within) => said(label(name), within),
    /** Nothing of `what` is left (or was ever) on the page. */
    async none(what) {
      await (typeof what === 'string' ? page.getByText(what) : what).first().waitFor({ state: 'detached' })
    },
    /** Answers the question the page asks before it does something. */
    async sure(name = 'confirm') {
      const asked = page.getByTestId('desk-ask')
      await asked.waitFor()
      await button(name, asked).click()
      await asked.waitFor({ state: 'detached' })
    },
    openPane: (id) => page.locator(`[data-testid="sidebar-pane"][data-session-id="${id}"]`).click(),
    focus: () => page.evaluate(() => document.activeElement?.dataset.sessionId ?? document.activeElement?.dataset.testid ?? document.activeElement?.tagName),
    async disabled(control) {
      await control.first().waitFor()
      const node = await control.first().elementHandle()
      await page.waitForFunction((it) => it.matches(':disabled'), node).catch(async () => assert.fail('Enabled: ' + (await control.first().textContent())))
    },
  }
}

/** A person whose account has the simulated Mac, for the cases about what a computer has. */
async function desk(world, shown) {
  const net = {}
  const { context, tab: page } = await world.open('ko-KR', net)
  shown(page)
  const hand = hands(page)
  const mac = world.machines[0].invitation.serverId
  const fixture = (data) => world.command('fixture ' + JSON.stringify(data))
  await world.signUp({ context, tab: page })
  await page.reload()
  const { code, fingerprint } = await world.command('begin')
  await page.locator('.codeWay summary').click()
  await page.locator('input[name=code]').fill(code)
  await hand.press('inspect')
  await hand.said(fingerprint)
  await hand.press('confirmLink')
  await hand.says('linked')
  assert.equal((await world.command('poll')).linked, true)
  await page.getByTestId('sidebar').waitFor()
  return {
    ...world, ...hand, page, context, net, mac, fixture,
    /** The computer as `data` says, freshly opened. */
    async has(data = {}) {
      await fixture({ ...quiet, ...data })
      net.client = world.newClient()
      await page.setViewportSize({ width: 1280, height: 800 })
      await page.goto(origin)
      await page.locator('.hosts select').selectOption(mac)
      await live(page)
      await page.getByTestId('sidebar').waitFor()
    },
    /** What the browser asked of the computer since the last look: `{actions, answered, bots, loops}`. */
    asked: () => fixture({}),
    async write(text) {
      await page.getByTestId('composer-input').fill(text)
      await page.getByTestId('composer-primary').click()
    },
    every: (name, input) => world.everySize(name, page, input),
  }
}

export const deskCases = {
  // ---- conversation ----
  async 'flow: the diagram comes first and the conversation is one press away'(d) {
    await d.has({ flow: true, running: ['flow'], sessions: [flowPane(), pane('one', 'Other')] })
    await d.openPane('flow')
    await d.said('The token check compares the wrong field.', d.id('desk-flow'))
    await d.said('Find the login code', d.id('desk-flow'))
    await d.every('flow', true)
    await d.press('chatView')
    await d.said('First answer', d.page.locator('.transcript'))
    await d.press('flowView')
    await d.said('Fix it and add a test', d.id('desk-flow'))
  },
  async 'flow: the timeline shows every request, and the computer keeps its own view'(d) {
    await d.has({ flow: true, running: ['flow'], sessions: [flowPane()] })
    await d.openPane('flow')
    const look = (mode) => d.id('mighty').locator(`.mighty-switch [data-presentation=${mode}]`)
    await look('timeline').click()
    const timeline = d.id('mighty-timeline')
    await timeline.locator('[data-run-id]').nth(1).waitFor()
    assert.deepEqual(await timeline.locator('[data-run-id]').evaluateAll((all) => all.map((one) => one.dataset.runId)), ['r1', 'r2'])
    await d.said('Find where the login fails', timeline)
    await d.said('Fix it and add a test', timeline)
    await d.every('timeline', true)
    await look('diagram').click()
    await d.said('Find the login code', d.id('mighty-diagram'))
    // Another visit starts from the view the computer shows: this tab's choice never reached it.
    await d.has({ flow: true, running: ['flow'], sessions: [flowPane()] })
    await d.openPane('flow')
    await d.id('mighty-diagram').waitFor()
  },
  async 'conversation: a request is sent once and answered, and the box is empty again'(d) {
    await d.has()
    await d.openPane('one')
    await d.write('Add a test for the login')
    await d.says('taskAccepted')
    await d.said('Done: Add a test for the login', d.page.locator('.transcript'))
    assert.equal(await d.id('composer-input').inputValue(), '')
    const { actions } = await d.asked()
    assert.deepEqual(actions.map(([action, id, body]) => [action, id, body.text]), [['web-submit', 'one', 'Add a test for the login']])
  },
  async 'conversation: a request to a busy window waits in the computer’s queue'(d) {
    await d.has({ sessions: [pane('one', 'Login fix', { status: 'running' })], running: ['one'], queued: { one: ['Waiting already'] } })
    await d.openPane('one')
    await d.write('And then this')
    await d.says('taskQueued')
    assert.equal(await d.id('composer-input').inputValue(), '')
    assert.deepEqual((await d.asked()).actions.map(([action, id, body]) => [action, id, body.text]), [['web-submit', 'one', 'And then this']])
    await d.every('queued', true)
  },
  async 'conversation: a request whose answer was lost is looked up after reconnecting, never sent again'(d) {
    await d.has()
    await d.openPane('one')
    // Everything the window needs has arrived; only the answer to the request gets lost.
    await d.said('First answer')
    await d.id('composer-input').waitFor()
    d.wire.deaf = true
    try {
      await d.write('Only once')
      const sent = []
      for (const end = Date.now() + 15_000; !sent.length; await d.page.waitForTimeout(50)) {
        assert.ok(Date.now() < end, 'The request never reached the computer')
        sent.push(...(await d.asked()).actions)
      }
      assert.deepEqual(sent.map(([action, id, body]) => [action, id, body.text]), [['web-submit', 'one', 'Only once']])
    } finally {
      for (const socket of d.sockets) socket.close()
      d.wire.deaf = false
    }
    await d.press('reconnect')
    const receipts = d.page.locator('.receipts')
    await d.says('received', receipts)
    await d.said('Done: Only once', d.page.locator('.transcript'))
    await d.page.waitForFunction(() => document.querySelector('[data-testid="composer-input"]')?.value === '')
    assert.deepEqual((await d.asked()).actions, [])
    await d.every('receipt', true)
    await d.press('dismiss', receipts)
    await receipts.waitFor({ state: 'detached' })
  },
  async 'conversation: without a network the page says so, and comes back by itself with the unsent text'(d) {
    await d.has()
    await d.openPane('one')
    await d.id('composer-input').fill('Half a thought')
    await d.context.setOffline(true)
    try {
      await d.button('reconnect').waitFor()
      // What was open stays, and nothing can be sent (MC-546).
      await d.said('First answer', d.page.locator('.transcript'))
      await d.disabled(d.id('composer-primary'))
      await d.every('offline', true)
    } finally {
      await d.context.setOffline(false)
    }
    await live(d.page)
    assert.equal(await d.id('composer-input').inputValue(), 'Half a thought')
    assert.ok(await d.id('composer-primary').isEnabled())
    assert.deepEqual((await d.asked()).actions, [])
  },
  async 'stored: a slow computer opens with its last screens, and its answer takes their place under what is being typed'(d) {
    const began = Date.now()
    await d.has()
    await d.openPane('one')
    await d.said('First answer', d.page.locator('.transcript'))
    // This visit's, not an earlier case's.
    await storedWhen(d.page, ({ panesAt }) => panesAt >= began)
    d.wire.hold()
    try {
      await d.fixture({ ...quiet, sessions: [pane('one', 'Login fixed', { logs: [entry('one-new', 'assistant', 'Later answer', -1)] })] })
      await d.page.reload()
      await d.page.locator('.hosts select').selectOption(d.mac)
      await d.openPane('one')
      await d.said('First answer', d.page.locator('.transcript'))
      await d.said(label('web.client.lastData', { time: '' }).split('·')[0].trim(), d.id('away'))
      await d.id('composer-input').fill('Typed meanwhile')
      await d.disabled(d.id('composer-primary'))
      await d.page.keyboard.press('Enter')
      await d.every('stored', true)
      assert.deepEqual((await stored(d.page, ['Login fix', 'First answer', 'Atlas'])).readable, [])
      await d.id('composer-input').focus()
    } finally {
      d.wire.release()
    }
    await live(d.page)
    await d.said('Later answer', d.page.locator('.transcript'))
    await d.said('Login fixed', d.id('sidebar'))
    await d.none(d.page.locator('.transcript').getByText('First answer'))
    assert.equal(await d.focus(), 'composer-input')
    assert.equal(await d.id('composer-input').inputValue(), 'Typed meanwhile')
    assert.ok(await d.id('composer-primary').isEnabled())
    assert.deepEqual((await d.asked()).actions, [])
  },
  async 'stored: a computer out of reach shows its last screens with the reason, and Reconnect goes on from there'(d) {
    const began = Date.now()
    await d.has({ sessions: [pane('one', 'Login fix'), pane('two', 'Never opened')] })
    await d.openPane('one')
    await d.said('First answer', d.page.locator('.transcript'))
    // This visit's, not an earlier case's.
    await storedWhen(d.page, ({ panesAt }) => panesAt >= began)
    d.wire.down = true
    try {
      await d.page.reload()
      await d.page.locator('.hosts select').selectOption(d.mac)
      await d.button('reconnect', d.id('away')).waitFor()
      await d.openPane('one')
      await d.said('First answer', d.page.locator('.transcript'))
      await d.disabled(d.id('composer-primary'))
      await d.openPane('two')
      await d.said(label('web.client.notStored'))
      assert.equal(await d.id('composer-primary').count(), 0)
      await d.every('unreachable')
    } finally {
      d.wire.down = false
    }
    await d.press('reconnect', d.id('away'))
    await live(d.page)
    await d.said('First answer', d.page.locator('.transcript'))
    await d.id('composer-input').waitFor()
  },
  async 'conversation: stopping asks first, and Cancel stops nothing'(d) {
    await d.has({ sessions: [pane('one', 'Login fix', { status: 'running' })], running: ['one'] })
    await d.openPane('one')
    const stop = d.id('composer-primary')
    await stop.click()
    await d.said(label('stopHelp'))
    await d.every('stop')
    await d.sure('cancel')
    assert.deepEqual((await d.asked()).actions, [])
    await stop.click()
    await d.sure()
    await d.says('taskStopped')
    assert.deepEqual((await d.asked()).actions.map(([action, id]) => [action, id]), [['stop', 'one']])
  },
  async 'conversation: earlier entries load above, and changed files are listed'(d) {
    const logs = Array.from({ length: 130 }, (_, n) => entry('e' + n, n % 2 ? 'assistant' : 'user', `Line ${n}.`, n - 200))
    await d.has({ sessions: [pane('one', 'Long talk', { logs })], changes: ['src/login.ts', 'src/' + long + '.ts'] })
    await d.openPane('one')
    await d.said('Line 129.')
    assert.equal(await d.page.getByText('Line 0.', { exact: true }).count(), 0)
    while (await d.button('older').count()) {
      const first = await d.page.locator('.turn').first().textContent()
      await d.press('older')
      await d.page.waitForFunction((before) => document.querySelector('.turn')?.textContent !== before, first)
    }
    await d.page.getByText('Line 0.', { exact: true }).waitFor()
    assert.equal(await d.page.locator('.turn').count(), 130)
    await d.page.locator('details.files summary').click()
    await d.said('src/login.ts')
    await d.every('files', true)
  },
  async 'conversation: long words, code and tables stay inside a phone'(d) {
    const text = `${long}\n\n\`\`\`ts\nconst ${long} = 1\n\`\`\`\n\n| a | b |\n|---|---|\n| ${long} | two |\n\nhttps://example.test/${long}`
    await d.has({ sessions: [pane('one', long, { logs: [entry('i', 'user', long), entry('o', 'assistant', text)] })], workspaces: [{ id: 'w', name: long }] })
    await d.openPane('one')
    await d.page.locator('.transcript').waitFor()
    await d.every('long-text', true)
  },
  async 'conversation: text over the limit is refused before it is sent'(d) {
    await d.has()
    await d.openPane('one')
    await d.id('composer-input').fill('가'.repeat(11_000))
    await d.says('tooLong')
    await d.disabled(d.id('composer-primary'))
    await d.id('composer-input').fill('short')
    await d.none(label('tooLong'))
    assert.ok(await d.id('composer-primary').isEnabled())
  },
  async 'settings: the model and the permission mode change, and full access is not offered'(d) {
    const settings = {
      editable: true, model: 'default', permissionMode: 'manual',
      options: {
        models: [{ id: 'default', label: 'Default' }, { id: 'opus', label: 'Opus' }],
        permissionModes: [{ id: 'manual', label: 'Ask' }, { id: 'acceptEdits', label: 'Accept edits' }, { id: 'fullAccess', label: 'Full access' }],
      },
    }
    await d.has({ settings: { one: settings }, scope: { ...scope, settings: true } })
    await d.openPane('one')
    await d.page.locator('[data-pill="model"]').click()
    await d.page.locator('[data-menu="model"]').getByText('Opus').click()
    await d.says('settingsChanged')
    await d.page.locator('[data-pill="permission"]').click()
    const menu = d.page.locator('[data-menu="permission"]')
    await menu.getByText('Accept edits').waitFor()
    assert.equal(await menu.getByText('Full access').count(), 0)
    await menu.getByText('Accept edits').click()
    await d.page.locator('[data-pill="permission"]').getByText('Accept edits').waitFor()
    assert.deepEqual((await d.asked()).actions, [
      ['settings', 'one', { agentViewMode: 'keep', model: 'opus' }],
      ['settings', 'one', { agentViewMode: 'keep', permissionMode: 'acceptEdits' }],
    ])
  },
  async 'settings: they cannot change unless the computer lets this browser'(d) {
    const settings = { editable: true, model: 'default', permissionMode: 'manual', options: { models: [{ id: 'default', label: 'Default' }, { id: 'opus', label: 'Opus' }], permissionModes: [{ id: 'manual', label: 'Ask' }] } }
    await d.has({ settings: { one: settings } })
    await d.openPane('one')
    await d.id('composer-input').waitFor()
    await d.said('First answer')
    assert.equal(await d.page.locator('[data-pill]').count(), 0)
    // While the window runs they are read only, and say why.
    await d.has({ settings: { one: settings }, scope: { ...scope, settings: true }, sessions: [pane('one', 'Login fix', { status: 'running' })], running: ['one'] })
    await d.openPane('one')
    for (const name of ['model', 'permission']) {
      const pill = d.page.locator(`[data-pill="${name}"]`)
      await d.disabled(pill)
      assert.ok((await pill.getAttribute('title')).includes(label('settingsWhileRunning')))
    }
  },
  async 'new window: a computer with no agent to offer says so'(d) {
    await d.has({ agents: [] })
    await d.id('sidebar-add').first().click()
    await d.says('noAgent')
    await d.disabled(d.page.locator('form button[type=submit]'))
  },
  async 'new window: it opens with the chosen agent'(d) {
    await d.has()
    await d.id('sidebar-add').first().click()
    await d.page.getByRole('heading', { name: label('newWindow') }).waitFor()
    await d.every('new-window')
    await d.page.getByLabel(label('agent')).selectOption('codex')
    await d.page.locator('form button[type=submit]').click()
    await d.page.locator('.conversation').getByText('New window').first().waitFor()
    assert.deepEqual((await d.asked()).actions.map(([action, id, body]) => [action, id, body.provider]), [['web-create', 'w', 'codex']])
  },
  async 'workspaces: search narrows the list, and an empty computer says so'(d) {
    await d.has({ workspaces: [{ id: 'w', name: 'Atlas' }, { id: 'v', name: 'Borealis' }], sessions: [pane('one', 'Login fix'), pane('two', 'Billing', { workspaceId: 'v' })], scope: { ...scope, workspaces: ['w', 'v'] } })
    await d.said('Billing', d.id('sidebar'))
    await d.page.locator('input[type=search]').fill('Borealis')
    await d.none(d.id('sidebar').getByText('Login fix'))
    await d.said('Billing', d.id('sidebar'))
    await d.page.locator('input[type=search]').fill('')
    await d.said('Login fix', d.id('sidebar'))
    // One workspace folds; the other stays open.
    const fold = d.page.locator('[data-workspace-id="w"] .sidebar-disclosure')
    await fold.click()
    await d.none(d.id('sidebar').getByText('Login fix'))
    assert.equal(await fold.getAttribute('aria-expanded'), 'false')
    await d.said('Billing', d.id('sidebar'))
    await fold.click()
    await d.said('Login fix', d.id('sidebar'))
    await d.has({ workspaces: [], sessions: [], scope: { ...scope, workspaces: [] } })
    await d.says('empty')
    await d.every('empty')
  },
  async 'workspaces: a window outside this browser’s share is not listed, and one that closes says so'(d) {
    await d.has({ workspaces: [{ id: 'w', name: 'Atlas' }, { id: 'v', name: 'Secret' }], sessions: [pane('one', 'Login fix'), pane('two', 'Hidden', { workspaceId: 'v' })] })
    await d.openPane('one')
    await d.said('First answer')
    assert.equal(await d.page.getByText(/Hidden|Secret/).count(), 0)
    await d.fixture({ sessions: [] })
    await d.says('gone')
  },

  // ---- inbox ----
  async 'inbox: one choice, several choices and an own answer go back together'(d) {
    await d.has({ sessions: [pane('one', 'Login fix', { status: 'running' })], running: ['one'], permissions: [question('q', [choice('Store', 'Which store?'), choice('Extras', 'What else?', true), choice('Name', 'Which name?')])] })
    await d.id('sidebar-inbox').click()
    assert.equal(await d.page.locator('.sidebar-review-count').textContent(), '1')
    await d.page.locator('.listing .item').first().click()
    const part = (n) => d.page.locator('fieldset').nth(n)
    const submit = d.button('phone.questionnaire.submit')
    await d.disabled(submit)
    await part(0).getByRole('radio', { name: /Postgres/ }).check()
    await part(0).getByRole('radio', { name: /SQLite/ }).check()
    await part(1).getByRole('checkbox', { name: /Postgres/ }).check()
    await part(1).getByRole('checkbox', { name: /SQLite/ }).check()
    // Not every question has an answer yet.
    await d.disabled(submit)
    await part(2).getByRole('textbox').fill('atlas-db')
    await d.every('question')
    await d.press('phone.questionnaire.submit')
    await d.says('sentAnswer')
    const { answered, answers } = await d.asked()
    assert.deepEqual(answered, [['one', 'q', '3 answers']])
    assert.deepEqual(Object.values(answers[0]), [[['SQLite'], null], [['Postgres', 'SQLite'], null], [[], 'atlas-db']])
    await d.disabled(d.button('phone.questionnaire.submit'))
  },
  async 'inbox: a plan is approved, or sent back with what to change'(d) {
    const plan = (id) => ({ id, pane: 'one', tool: 'ExitPlanMode', summary: 'plan', input: { plan: '# Plan\n\n1. Change the token check\n2. Add a test' } })
    const open = async (id) => {
      await d.has({ sessions: [pane('one', 'Login fix', { status: 'running' })], running: ['one'], permissions: [plan(id)] })
      await d.openPane('one')
      await d.press('viewRequest')
      await d.said('Change the token check')
    }
    await open('p1')
    await d.every('plan')
    await d.press('plan.card.approveConfirm')
    await d.says('sentAnswer')
    assert.deepEqual((await d.asked()).answered, [['one', 'p1', 'approveConfirmEach']])
    await open('p2')
    await d.disabled(d.button('plan.card.revise'))
    await d.page.getByLabel(label('giveFeedback')).fill('Keep the old check too')
    await d.disabled(d.button('plan.card.approveConfirm'))
    await d.press('plan.card.revise')
    await d.says('sentAnswer')
    const { answered, answers } = await d.asked()
    assert.deepEqual(answered, [['one', 'p2', 'revise']])
    assert.deepEqual(answers, ['Keep the old check too'])
  },
  async 'inbox: a request is refused, and one only the app may answer offers nothing'(d) {
    const asks = (id, more) => ({ id, pane: 'one', tool: 'Bash', summary: 'Run a command', input: { command: 'rm notes.txt' }, ...more })
    const open = async (request) => {
      await d.has({ sessions: [pane('one', 'Login fix', { status: 'running' })], running: ['one'], permissions: [request] })
      await d.id('sidebar-inbox').click()
      await d.page.locator('.listing .item').first().click()
      await d.said('rm notes.txt')
    }
    await open(asks('no'))
    await d.press('permission.deny')
    await d.says('sentAnswer')
    assert.deepEqual((await d.asked()).answered, [['one', 'no', 'deny']])
    await open(asks('app', { appOnly: true }))
    await d.says('hostOnly')
    assert.equal(await d.button('permission.allowOnce').count(), 0)
    await d.every('app-only')
  },
  async 'inbox: a request answered elsewhere is settled, not swapped for another'(d) {
    const asks = (id, text) => ({ id, pane: 'one', tool: 'Bash', summary: text, input: { command: text } })
    await d.has({ sessions: [pane('one', 'Login fix', { status: 'running' })], running: ['one'], permissions: [asks('a', 'echo first')] })
    await d.openPane('one')
    await d.press('viewRequest')
    await d.said('echo first')
    // The command ran and the window asked for its next one.
    const ran = pane('one', 'Login fix', { status: 'running' })
    ran.logs.push(entry('ran', 'output', 'first', -1))
    await d.fixture({ sessions: [ran], permissions: [asks('b', 'echo second')] })
    await d.none(d.page.locator('.detail').getByText('echo first'))
    await d.says('settled')
    assert.equal(await d.button('permission.allowOnce').count(), 0)
  },
  async 'inbox: many results scroll, none over another'(d) {
    await d.has({ sessions: Array.from({ length: 30 }, (_, n) => pane('p' + n, 'Window ' + n)) })
    await d.id('sidebar-inbox').click()
    await d.page.locator('.listing .item').nth(29).waitFor()
    await d.every('results')
  },
  async 'inbox: a loop that ended is a result, which opens its report'(d) {
    await d.has(withLoops(loop({ state: 'failed', stopReason: 'maxIterations', phase: 'done', criteria: criteria('failed'), guard, finishedAt: at(-1) })))
    await d.id('sidebar-inbox').click()
    const item = d.page.locator('.listing .item').filter({ hasText: label('loop.ui.state.failed') })
    await d.says('loop.ui.stop.maxIterations', item)
    await item.click()
    await d.page.locator('[data-testid="loop-detail"][data-loop-id="loop"]').waitFor()
  },
  async 'inbox: a bot’s job is approved, and a report opens the run it came from'(d) {
    await d.has({ bots: bots('to-approve'), sessions: botPanes() })
    await d.id('sidebar-inbox').click()
    await d.page.locator('.listing .item').filter({ hasText: 'PR 5' }).click()
    await d.said('check commit')
    await d.every('inbox')
    await d.page.locator('.detail').getByRole('button', { name: label('approveRun'), exact: true }).click()
    await d.says('settled')
    assert.deepEqual((await d.asked()).bots.map(([route]) => route.slice(-2)), [['to-approve', 'approve']])
    await d.page.locator('.listing .item').filter({ hasText: 'The weekly check failed' }).click()
    await d.press('original')
    await d.said('Run the weekly check')
    await d.said('Check 3 failed')
    await d.every('report')
  },

  // ---- bots ----
  async 'bots: a job runs, turns off and on, and the bot sleeps and wakes, each asked first'(d) {
    await d.has({ bots: bots(), sessions: botPanes() })
    await d.id('sidebar-tab-bots').click()
    await d.page.locator('[data-testid="sidebar-bot"][data-session-id="s1"]').click()
    const weekly = () => d.id('bot-home-job').filter({ hasText: 'weekly' })
    await weekly().waitFor()
    await d.every('bot')
    await weekly().getByTestId('bot-home-run').click()
    await d.sure('cancel')
    assert.deepEqual((await d.asked()).bots, [])
    await weekly().getByTestId('bot-home-run').click()
    await d.sure()
    await d.says('received')
    await weekly().getByRole('checkbox').click()
    await d.sure()
    await weekly().getByText(label('botHome.off'), { exact: true }).waitFor()
    await d.id('bot-home-sleep').click()
    await d.sure()
    await d.page.locator('[data-testid="bot-home-sleep"]:checked:enabled').waitFor()
    assert.deepEqual((await d.asked()).bots.map(([route, body]) => [route[2], body.job]), [['run', 'weekly'], ['disable', 'w:app:s:weekly'], ['sleep', undefined]])
    await d.id('bot-home-sleep').click()
    await d.sure()
    await d.page.locator('[data-testid="bot-home-sleep"]:not(:checked):enabled').waitFor()
    assert.deepEqual((await d.asked()).bots.map(([route]) => route[2]), ['wake'])
  },
  async 'bots: an approval is skipped in the bot’s own screen, and its chat opens'(d) {
    await d.has({ bots: bots('to-skip'), sessions: botPanes() })
    await d.id('sidebar-tab-bots').click()
    await d.page.locator('[data-testid="sidebar-bot"][data-session-id="s1"]').click()
    await d.press('automation.approvals.skip', d.id('bot-home-needs'))
    await d.id('bot-home-needs').waitFor({ state: 'detached' })
    assert.deepEqual((await d.asked()).bots.map(([route]) => route.slice(-2)), [['to-skip', 'skip']])
    await d.press('chat')
    await d.said('First answer', d.page.locator('.transcript'))
  },
  async 'bots: a report reads in full, its links open only web addresses, and the list’s own menu puts a bot to sleep'(d) {
    const data = bots()
    data.reports[0].items = [{ text: 'The pull request', url: 'https://example.test/pull/5' }, { text: 'A trap', url: 'javascript:alert(1)' }]
    await d.has({ bots: data, sessions: botPanes() })
    await d.page.evaluate(() => {
      window.qaOpened = []
      window.open = (...asked) => (window.qaOpened.push(asked), null)
    })
    await d.id('sidebar-tab-bots').click()
    const row = d.page.locator('[data-testid="sidebar-bot"][data-session-id="s1"]')
    await row.click()
    const reports = d.id('bot-home-reports')
    await reports.locator('.report-card-head').click()
    await d.said('Check 3 failed', reports)
    await d.every('bot-report')
    await reports.getByRole('button', { name: 'A trap' }).click()
    await reports.getByRole('button', { name: 'The pull request' }).click()
    await d.page.waitForFunction(() => window.qaOpened.length > 0)
    assert.deepEqual(await d.page.evaluate(() => window.qaOpened), [['https://example.test/pull/5', '_blank', 'noopener,noreferrer']])
    await row.click({ button: 'right' })
    await d.page.getByRole('menuitem', { name: label('bot.menu.sleep') }).click()
    await d.sure()
    await d.page.locator('[data-testid="bot-home-sleep"]:checked:enabled').waitFor()
    assert.deepEqual((await d.asked()).bots.map(([route]) => route[2]), ['sleep'])
  },
  async 'bots: a computer without bots says so, and one that shares none has no tab'(d) {
    await d.has({ bots: { ...bots(), bots: [], approvals: [], reports: [] } })
    await d.id('sidebar-tab-bots').click()
    await d.said(label('bot.sidebar.empty'))
    await d.has({ capabilities: [] })
    await d.openPane('one')
    await d.said('First answer')
    assert.equal(await d.id('sidebar-tab-bots').count(), 0)
    assert.equal(await d.id('sidebar-tab-loops').count(), 0)
  },

  // ---- loops ----
  async 'loops: a report shows its turns, and a note, a pause, a resume and a stop reach the computer'(d) {
    await d.has({ ...withLoops(loop()), sessions: [pane('one', 'Sync loop', { status: 'running' })], running: ['one'] })
    await d.id('sidebar-tab-loops').click()
    await d.page.locator('[data-testid="sidebar-loop-row"][data-loop-id="loop"]').click()
    await d.id('loop-detail').waitFor()
    await d.said('src/main.ts', d.id('loop-round-file'))
    await d.said('2 tests failed')
    await d.every('loop')
    await d.id('loop-note-input').fill('Look at the parser')
    await d.id('loop-note-send').click()
    await d.said('Look at the parser', d.id('loop-agent-note'))
    await d.id('loop-pause').click()
    await d.id('loop-resume').click()
    await d.id('loop-pause').waitFor()
    await d.id('loop-stop').click()
    await d.sure('cancel')
    await d.id('loop-stop').click()
    await d.sure()
    await d.said(label('loop.ui.state.stopped'), d.id('loop-detail-state'))
    await d.id('loop-stop').waitFor({ state: 'detached' })
    assert.deepEqual((await d.asked()).loops, [['note', 'loop', { text: 'Look at the parser' }], ['pause', 'loop', {}], ['resume', 'loop', {}], ['stop', 'loop', {}]])
  },
  async 'loops: a new one starts with the checks and limits chosen, never above the computer’s'(d) {
    await d.has(withLoops())
    await d.id('sidebar-tab-loops').click()
    await d.id('sidebar-start-loop').click()
    const sheet = d.id('loop-create-sheet')
    await d.disabled(d.button('draft', sheet))
    await sheet.getByRole('textbox', { name: label('loop.ui.create.goal') }).fill('Make the tests pass')
    await d.every('loop-create')
    await d.press('draft', sheet)
    const start = d.button('loop.ui.create.start', sheet)
    const count = sheet.getByRole('spinbutton').first()
    await count.fill('11')
    await d.says('loopLimitError')
    await d.disabled(start)
    await count.fill('3')
    await sheet.getByRole('checkbox', { name: /The tests pass/ }).uncheck()
    await d.disabled(start)
    await sheet.getByRole('checkbox', { name: /The types check/ }).check()
    await d.every('loop-review')
    await start.click()
    await d.id('loop-detail').waitFor()
    const { loops } = await d.asked()
    assert.deepEqual(loops.map(([verb]) => verb), ['draft', 'start'])
    assert.ok(!JSON.stringify(loops).includes('secret command'))
    assert.equal(loops[1][2].limits.maxIterations, 3)
    assert.ok(!JSON.stringify(loops[1][2].criteria).includes('"tests"'))
  },
  async 'loops: a new one takes the improvement chosen, and leaves out the saved points when told to'(d) {
    await d.has({ ...withLoops(), capabilities: improving })
    await d.id('sidebar-tab-loops').click()
    await d.id('sidebar-start-loop').click()
    const sheet = d.id('loop-create-sheet')
    await sheet.getByRole('textbox', { name: label('loop.ui.create.goal') }).fill('Make the tests pass')
    await d.press('draft', sheet)
    await d.said('When a test fails twice: read its log first', d.id('loop-create-points'))
    await d.id('loop-create-judge').selectOption('codex')
    await d.id('loop-create-propose').selectOption('auto')
    await d.id('loop-create-rubric').fill('Read it as a new user would')
    await d.id('loop-create-improve-rounds').selectOption('2')
    await d.id('loop-create-after').scrollIntoViewIfNeeded()
    await d.every('loop-improve')
    await d.id('loop-create-points').getByRole('checkbox').uncheck()
    await d.none(d.id('loop-create-points').getByRole('listitem'))
    await d.button('loop.ui.create.start', sheet).click()
    await d.id('loop-detail').waitFor()
    const [, [verb, , { judge, propose, rubric, improve, usePoints }]] = (await d.asked()).loops
    assert.deepEqual([verb, judge, propose, rubric, improve.rounds, usePoints], ['start', 'codex', 'auto', 'Read it as a new user would', 2, false])
    assert.ok(improve.lenses.length)
  },
  async 'loops: what a finished one taught is edited and saved, or dropped, and an older app’s is not shown'(d) {
    const nextLoopPoint = {
      at: at(-1), state: 'proposed', situation: 'A sync test fails twice', action: 'Read its log before editing', agent: 'codex',
      evidence: [{ kind: 'criterion', n: 2, criterion: 'c1', text: 'App checks', times: 2 }, { kind: 'judge', n: 1, text: 'The log was not read' }],
    }
    const taught = (id) => loop({ id, title: 'Loop ' + id, state: 'passed', stopReason: 'passed', criteria: criteria('passed'), phase: 'done', guard, finishedAt: at(-1), startedAt: at(-60), nextLoopPoint })
    const open = async (id) => {
      await d.page.locator(`[data-testid="sidebar-loop-row"][data-loop-id="${id}"]`).click()
      await d.page.locator(`[data-testid="loop-detail"][data-loop-id="${id}"]`).waitFor()
    }
    await d.has({ ...withLoops(taught('saved'), taught('dropped')), capabilities: improving })
    await d.id('sidebar-tab-loops').click()
    await open('saved')
    await d.said('A sync test fails twice', d.id('loop-points'))
    await d.id('loop-points').scrollIntoViewIfNeeded()
    await d.every('loop-point')
    await d.id('loop-point-edit').click()
    await d.id('loop-point-action').fill('Read the whole log first')
    await d.id('loop-point-save').click()
    await d.says('loop.ui.point.chip.saved', d.id('loop-points'))
    await d.said('Read the whole log first', d.id('loop-points'))
    await open('dropped')
    await d.id('loop-point-drop').click()
    await d.none(d.id('loop-points'))
    assert.deepEqual((await d.asked()).loops, [
      ['point', 'saved', { save: true, situation: 'A sync test fails twice', action: 'Read the whole log first' }], ['point', 'dropped', { save: false }],
    ])
    await d.has(withLoops(taught('old')))
    await d.id('sidebar-tab-loops').click()
    await open('old')
    await d.said(label('loop.ui.state.passed'), d.id('loop-detail-state'))
    assert.equal(await d.id('loop-points').count(), 0)
  },
  async 'loops: each way a loop ends has its own words, and none can be steered after'(d) {
    const ended = (id, state, stopReason, status, more) => loop({ id, title: 'Loop ' + id, state, stopReason, criteria: criteria(status), phase: 'done', guard, finishedAt: at(-1), startedAt: at(-60), ...more })
    const list = [
      ended('passed', 'passed', 'passed', 'passed'),
      ended('failed', 'failed', 'maxIterations', 'failed'),
      ended('stopped', 'stopped', 'person', 'pending'),
      ended('done', 'passed', 'passed', 'passed', { completedAt: at(-1) }),
    ]
    await d.has(withLoops(...list))
    await d.id('sidebar-tab-loops').click()
    for (const { id, state, stopReason } of list) {
      const row = d.page.locator(`[data-testid="sidebar-loop-row"][data-loop-id="${id}"]`)
      if (!(await row.count())) await d.id('sidebar-loop-group-completed').getByRole('button').first().click()
      await row.click()
      await d.page.locator(`[data-testid="loop-detail"][data-loop-id="${id}"]`).waitFor()
      await d.said(label('loop.ui.state.' + state), d.id('loop-detail-state'))
      if (stopReason !== 'passed') await d.said(label('loop.ui.stop.' + stopReason), d.id('loop-detail'))
      for (const control of ['loop-stop', 'loop-pause', 'loop-resume', 'loop-note-input', 'loop-discard', 'loop-delete']) assert.equal(await d.id(control).count(), 0, id + ' ' + control)
    }
    await d.every('loop-ended')
  },
  async 'loops: a computer with loops switched off has no loops tab'(d) {
    await d.has({ loops: { enabled: false, loops: [] } })
    await d.id('sidebar-tab-loops').waitFor({ state: 'detached' })
    await d.openPane('one')
    await d.said('First answer')
  },

  // ---- what this browser may do ----
  async 'access: a browser that may only look can do nothing'(d) {
    const asks = { id: 'a', pane: 'one', tool: 'Bash', summary: 'Run', input: { command: 'echo hi' } }
    await d.has({
      ...withLoops(loop()), bots: bots(), sessions: [pane('one', 'Login fix', { status: 'running' }), ...botPanes()], running: ['one'], permissions: [asks],
      scope: { ...scope, execute: false, respond: false },
    })
    await d.says('viewOnly')
    await d.disabled(d.id('sidebar-add'))
    await d.openPane('one')
    await d.says('lockedHelp')
    assert.equal(await d.page.locator('.deskComposer [data-testid="composer-primary"]:enabled').count(), 0)
    await d.every('read-only')
    // MC-558: a window offers only what this browser can answer. The inbox still shows what is asked.
    await d.says('hostOnly', d.page.locator('.conversation'))
    assert.equal(await d.button('viewRequest').count(), 0)
    await d.id('sidebar-inbox').click()
    await d.page.locator('.listing').getByRole('button', { name: /Login fix/ }).first().click()
    await d.said('echo hi')
    await d.says('hostOnly')
    assert.equal(await d.button('permission.allowOnce').count(), 0)
    await d.id('sidebar-tab-bots').click()
    await d.page.locator('[data-testid="sidebar-bot"][data-session-id="s1"]').click()
    await d.disabled(d.id('bot-home-run'))
    await d.disabled(d.id('bot-home-sleep'))
    await d.disabled(d.button('automation.approvals.run', d.id('bot-home-needs')))
    await d.id('sidebar-tab-loops').click()
    await d.page.locator('[data-testid="sidebar-loop-row"]').click()
    await d.disabled(d.id('loop-stop'))
    await d.disabled(d.id('sidebar-start-loop'))
    const seen = await d.asked()
    assert.deepEqual(seen, { actions: [], answered: [], answers: [], bots: [], loops: [] })
  },
  async 'access: less access on the computer takes effect in the open page'(d) {
    await d.has()
    await d.openPane('one')
    await d.id('composer-input').fill('Half a thought')
    await d.fixture({ scope: { ...scope, execute: false } })
    // The computer ends the link at once. Joined again, the page may only look.
    await d.says('revoked')
    await d.every('revoked')
    await d.press('reconnect')
    await d.says('lockedHelp')
    await d.disabled(d.id('sidebar-add'))
  },

  // ---- the page itself ----
  async 'page: the chosen colours stay after a reload'(d) {
    await d.has()
    const theme = () => d.page.evaluate(() => document.documentElement.dataset.theme)
    assert.equal(await theme(), 'light')
    await d.id('theme-toggle').click()
    assert.equal(await theme(), 'dark')
    await d.has()
    await d.page.waitForFunction(() => document.documentElement.dataset.theme === 'dark')
    await d.page.getByRole('button', { name: `${label('theme')}: ${label('themeSystem')}` }).click()
    assert.equal(await theme(), 'light')
    await d.has()
    assert.equal(await theme(), 'light')
    await d.page.emulateMedia({ colorScheme: 'dark' })
    await d.page.waitForFunction(() => document.documentElement.dataset.theme === 'dark')
    await d.page.emulateMedia({ colorScheme: 'light' })
  },
  async 'page: the keyboard opens a window, and Back on a phone returns to its row'(d) {
    await d.has({ sessions: [pane('one', 'Login fix'), pane('two', 'Billing')] })
    await d.page.setViewportSize({ width: 360, height: 740 })
    const row = d.page.locator('[data-testid="sidebar-pane"][data-session-id="two"]')
    await row.focus()
    await d.page.keyboard.press('Enter')
    await d.page.locator('.conversation').waitFor()
    await d.id('sidebar').waitFor({ state: 'hidden' })
    assert.ok(await d.page.evaluate(() => document.querySelector('.page')?.contains(document.activeElement)), 'Focus did not follow into the window')
    await d.press('goBack')
    await row.waitFor()
    assert.equal(await d.focus(), 'two')
  },
  async 'page: Escape closes a question and focus returns to what asked it'(d) {
    await d.has({ ...withLoops(loop()), sessions: [pane('one', 'Sync loop', { status: 'running' })], running: ['one'] })
    await d.id('sidebar-tab-loops').click()
    await d.page.locator('[data-testid="sidebar-loop-row"]').click()
    await d.id('loop-stop').click()
    await d.id('desk-ask').waitFor()
    assert.equal(await d.page.evaluate(() => document.activeElement?.textContent), label('cancel'))
    await d.page.keyboard.press('Escape')
    await d.id('desk-ask').waitFor({ state: 'detached' })
    await d.page.waitForFunction(() => document.activeElement?.dataset.testid === 'loop-stop')
    assert.deepEqual((await d.asked()).loops, [])
  },
}

// ---- accounts ----
/** Someone new with an account of their own, on the start page. */
async function person(world, shown, net) {
  const { context, tab: page } = await world.open('ko-KR', net)
  shown(page)
  await world.signUp({ context, tab: page })
  await page.reload()
  await page.getByText(label('account')).first().waitFor()
  const hand = hands(page)
  const id = () => world.auth.db.prepare('SELECT account FROM sessions ORDER BY rowid DESC LIMIT 1').get().account
  return {
    ...world, ...hand, page, context, account: id(),
    /** Ends sign-up as the Google sign-in would: a member with an address and a state. */
    member(account, email, status = 'active') {
      world.auth.db
        .prepare('INSERT INTO members(account,sub,email,name,status,created) VALUES(?,?,?,?,?,?) ON CONFLICT(account) DO UPDATE SET sub=excluded.sub,email=excluded.email,name=excluded.name,status=excluded.status')
        .run(account, 'sub-' + email, email, 'Test Person', status, Math.floor(Date.now() / 1000))
    },
    async code(text) {
      if (!(await page.locator('input[name=code]').count())) await hand.press('addComputer')
      if (!(await page.locator('.codeWay').evaluate((box) => box.open))) await page.locator('.codeWay summary').click()
      await page.locator('input[name=code]').fill(text)
    },
    reload: () => page.reload(),
    every: (name) => world.everySize(name, page),
  }
}
const unlinkPc = (world) => world.command('unlink-pc')

export const accountCases = {
  async 'code: Korean letters are read, a letter no code has is named, and a wrong code stays to be fixed'(world, shown) {
    const a = await person(world, shown)
    await a.code('ㅁㅠㅊㅇ1234')
    await a.says('codeHangul')
    assert.equal(await a.page.locator('input[name=code]').inputValue(), 'ABCD-1234')
    await a.code('ABCU-1234')
    await a.said(label('codeLetters', { letters: 'U' }))
    assert.equal(await a.page.locator('input[name=code]').getAttribute('aria-invalid'), 'true')
    // Backspace after the dash takes the letter before it, and the caret stays there.
    await a.code('ABCD-1234')
    await a.page.locator('input[name=code]').evaluate((box) => (box.focus(), box.setSelectionRange(5, 5)))
    await a.page.keyboard.press('Backspace')
    assert.equal(await a.page.locator('input[name=code]').inputValue(), 'ABC1-234')
    await a.page.keyboard.press('d')
    assert.equal(await a.page.locator('input[name=code]').inputValue(), 'ABCD-1234')
    await a.press('inspect')
    await a.says('linkExpired')
    assert.equal(await a.page.locator('input[name=code]').inputValue(), 'ABCD-1234')
    await a.every('wrong-code')
    await a.context.close()
  },
  async 'code: one that ran out, and one already used, add nothing'(world, shown) {
    const a = await person(world, shown)
    const old = await world.command('begin-pc')
    world.auth.db.exec('UPDATE linking SET expires=1')
    await a.code(old.code)
    await a.press('inspect')
    await a.says('linkExpired')
    const { code, fingerprint } = await world.command('begin-pc')
    await a.code(code)
    await a.press('inspect')
    await a.said(fingerprint)
    await a.press('confirmLink')
    await a.says('linked')
    const b = await person(world, shown)
    await b.code(code)
    await b.press('inspect')
    await b.says('linkExpired')
    await b.context.close()
    assert.equal((await world.command('poll-pc')).linked, true)
    await a.page.getByTestId('sidebar').waitFor()
    await a.context.close()
    await unlinkPc(world)
  },
  async 'nearby: a computer in the same network adds with one press, and a request that ran out says so'(world, shown) {
    await world.command('begin-pc')
    const a = await person(world, shown, { client: hostClient })
    await a.page.locator('ul.nearby').waitFor()
    world.auth.db.prepare('UPDATE linking SET expires=? WHERE account IS NULL').run(Math.floor(Date.now() / 1000) + 5)
    await a.reload()
    await a.page.locator('ul.nearby').waitFor()
    await a.every('nearby')
    await a.says('nearbyExpired')
    const { fingerprint } = await world.command('begin-pc')
    await a.said(fingerprint, a.page.locator('ul.nearby'))
    // Someone in another network sees nothing of it.
    const b = await person(world, shown)
    await b.says('waitingRequest')
    assert.equal(await b.page.locator('ul.nearby').count(), 0)
    await b.context.close()
    await a.page.getByRole('button', { name: `${label('addThis')} · Studio` }).click()
    await a.says('linked')
    assert.equal((await world.command('poll-pc')).linked, true)
    await a.page.getByTestId('sidebar').waitFor()
    // Unlinking asks first; Escape keeps the computer.
    await a.press('disconnect')
    await a.page.getByText(label('devicesAndAccount')).click()
    await a.press('unlink')
    await a.page.keyboard.press('Escape')
    await a.press('unlink')
    await a.every('unlink')
    await a.press('confirm')
    await a.page.locator('.hosts').waitFor({ state: 'detached' })
    assert.equal(world.auth.db.prepare('SELECT count(*) AS n FROM hosts').get().n, 0)
    await a.context.close()
    await unlinkPc(world)
  },
  async 'one-time: the pasted details connect without an account, and are forgotten on request'(world, shown) {
    const { context, tab: page } = await world.open()
    shown(page)
    const h = hands(page)
    await page.goto(origin)
    // The server's answer moves what is under the sign-in card, so a press as it lands can miss. The card's buttons are there before
    // it, disabled: only an enabled one says it has come.
    await page.getByRole('button', { name: label('login'), exact: true, disabled: false }).waitFor()
    await page.getByText(label('oneTime')).first().click()
    const paste = async (text) => {
      await page.locator('input[name=details]').fill(text)
      await h.press('phone.pair.connect')
    }
    await paste('not an invitation')
    await h.says('invalid')
    await world.everySize('one-time', page)
    await paste(JSON.stringify(world.machines[1].invitation))
    await page.getByTestId('sidebar').waitFor()
    await h.press('disconnect')
    await page.getByRole('button', { name: new RegExp(label('forgetTemporary')) }).click()
    await page.locator('.hosts').waitFor({ state: 'detached' })
    await context.close()
  },
  async 'account: deleting it asks first, needs a recent sign-in, and leaves nothing'(world, shown) {
    const a = await person(world, shown)
    const count = () => world.auth.db.prepare('SELECT count(*) AS n FROM accounts WHERE id=?').get(a.account).n
    const ask = async () => {
      if (!(await a.button('deleteAccount').isVisible())) await a.page.getByText(label('devicesAndAccount')).click()
      await a.press('deleteAccount')
      await a.says('deleteHelp')
    }
    await ask()
    await a.press('cancel')
    assert.equal(count(), 1)
    world.auth.db.prepare('UPDATE sessions SET fresh=1 WHERE account=?').run(a.account)
    await ask()
    await a.every('delete-account')
    await a.press('confirm')
    await a.says('signInAgain')
    assert.equal(count(), 1)
    world.auth.db.prepare('UPDATE sessions SET fresh=? WHERE account=?').run(Math.floor(Date.now() / 1000), a.account)
    await ask()
    await a.press('confirm')
    await a.button('login').waitFor()
    assert.equal(count(), 0)
    await a.context.close()
  },
  async 'account: disconnecting this browser signs it out'(world, shown) {
    const a = await person(world, shown)
    await a.page.getByText(label('devicesAndAccount')).click()
    await a.press('revoke')
    await a.press('confirm')
    await a.button('login').waitFor()
    assert.ok(world.auth.db.prepare('SELECT revoked FROM devices WHERE account=?').get(a.account).revoked)
    await a.context.close()
  },
  async 'account: signing out leaves nothing of a computer in the browser, not from another tab either'(world, shown) {
    const a = await person(world, shown)
    const { code, fingerprint } = await world.command('begin-pc')
    await a.code(code)
    await a.press('inspect')
    await a.said(fingerprint)
    await a.press('confirmLink')
    await a.says('linked')
    assert.equal((await world.command('poll-pc')).linked, true)
    await live(a.page)
    // Another tab has the computer open too, with what it would still write.
    const other = await a.context.newPage()
    await other.goto(origin)
    await other.locator('.hosts select').selectOption(world.machines[1].invitation.serverId)
    await live(other)
    const { keys, entries, bodies } = await storedWhen(a.page, (now) => now.entries >= 2)
    assert.deepEqual([keys, bodies], [1, entries])
    await a.press('disconnect')
    await a.press('signOut')
    await a.button('login').waitFor()
    await hands(other).button('login').waitFor()
    assert.equal(await other.getByTestId('sidebar').count(), 0)
    const none = (now) => now.keys + now.entries + now.bodies === 0
    await storedWhen(a.page, none)
    await other.close()
    await storedWhen(a.page, none)
    await a.context.close()
    await unlinkPc(world)
  },
  async 'account: signing out in one tab signs the other out'(world, shown) {
    const a = await person(world, shown)
    const other = await a.context.newPage()
    await other.goto(origin)
    await other.getByText(label('account')).first().waitFor()
    await a.press('signOut')
    await hands(other).button('login').waitFor()
    await a.context.close()
  },
  async 'account: an outage of the account server is told, and Refresh recovers'(world, shown) {
    const net = {}
    const a = await person(world, shown, net)
    net.out = true
    await a.press('refresh')
    await a.says('authOffline')
    await a.every('outage')
    net.out = false
    await a.press('refresh')
    await a.none(label('authOffline'))
    await a.context.close()
  },
  async 'account: one waiting for approval, and one blocked, see only that'(world, shown) {
    const a = await person(world, shown)
    a.member(a.account, 'waiting@example.test', 'pending')
    await a.reload()
    await a.says('pendingHelp')
    assert.equal(await a.button('addComputer').count(), 0)
    await a.every('pending')
    a.member(a.account, 'waiting@example.test', 'blocked')
    await a.press('refresh')
    await a.says('signinBlocked')
    assert.equal(await a.button('addComputer').count(), 0)
    await a.context.close()
  },
  async 'account: each way a Google sign-in fails has its own words'(world, shown) {
    const { context, tab: page } = await world.open()
    shown(page)
    for (const [result, name] of Object.entries({ closed: 'signinClosed', blocked: 'signinBlocked', taken: 'signinTaken', cancelled: 'signinCancelled', failed: 'signinFailed' })) {
      await page.goto('about:blank')
      await page.goto(origin + '/#signin=' + result)
      await page.getByText(label(name)).waitFor()
      assert.equal(new URL(page.url()).hash, '')
    }
    await world.everySize('signin-failed', page)
    await context.close()
  },
  async 'admin: an administrator approves, blocks and deletes accounts, and closes sign-up'(world, shown) {
    const someone = await person(world, shown)
    someone.member(someone.account, 'someone@example.test', 'pending')
    assert.equal(await someone.page.locator('.manageBtn').count(), 0)
    const a = await person(world, shown)
    a.member(a.account, 'admin@example.test')
    world.auth.db.prepare('INSERT OR REPLACE INTO admins(email,sub,at) VALUES(?,?,?)').run('admin@example.test', 'sub-admin@example.test', 1)
    await a.reload()
    await a.page.locator('.manageBtn').click()
    await a.says('serviceStatus')
    const row = a.page.locator('li.member').filter({ hasText: 'someone@example.test' })
    const status = () => world.auth.db.prepare('SELECT status FROM members WHERE account=?').get(someone.account)?.status
    const is = (word) => row.locator('.badge').getByText(label(word), { exact: true }).waitFor()
    await a.press('approve', row)
    await is('statusActive')
    assert.equal(status(), 'active')
    await a.every('admin')
    await a.press('block', row)
    await a.press('cancel')
    assert.equal(status(), 'active')
    await a.press('block', row)
    await a.press('confirm')
    await is('statusBlocked')
    assert.equal(status(), 'blocked')
    await a.press('unblock', row)
    await is('statusActive')
    await a.press('signupClosed')
    await a.says('closeSignupHelp')
    await a.press('confirm')
    await a.page.locator('.manage button[aria-pressed=true]').filter({ hasText: label('signupClosed') }).waitFor()
    await a.press('signupApproval')
    await a.page.locator('.manage button[aria-pressed=true]').filter({ hasText: label('signupApproval') }).waitFor()
    await a.press('deleteAccount', row)
    await a.press('confirm')
    await row.waitFor({ state: 'detached' })
    assert.equal(status(), undefined)
    await a.press('common.close')
    await a.button('signOut').waitFor()
    await someone.reload()
    await someone.button('login').waitFor()
    await someone.context.close()
    await a.context.close()
  },
  async 'page: a newer build on the server is offered, and the page’s own is not'(world, shown) {
    const net = {}
    const { context, tab: page } = await world.open('ko-KR', net)
    shown(page)
    await page.goto(origin)
    const own = (await page.locator('.intro').textContent()).match(/ · ([a-z0-9._-]+)\s*$/)?.[1]
    assert.ok(own, 'Build the page with a build ID first: MIGHTY_WEB_BUILD=preflight node_modules/.bin/vite build (in web/)')
    net.build = own
    await page.goto(origin)
    await page.getByRole('button', { name: label('login'), exact: true }).waitFor()
    assert.equal(await page.getByText(label('updateReady')).count(), 0)
    net.build = 'newer'
    await page.goto(origin)
    await page.getByText(label('updateReady')).waitFor()
    await world.everySize('update', page)
    net.build = own
    await page.getByRole('button', { name: label('updateNow') }).click()
    await page.getByText(label('updateReady')).waitFor({ state: 'detached' })
    await context.close()
  },
}

/** Runs the cases whose name holds `only`; a failure is told with its case, and the rest still run. */
export async function runCases(world, shown, list, only = '') {
  const run = Object.entries(list).filter(([name]) => name.includes(only))
  if (!run.length) return 0
  const failures = []
  const kit = list === deskCases ? await desk(world, shown) : world
  for (const [name, check] of run) {
    const seen = world.problems.length
    const began = performance.now()
    let tab
    try {
      await check(kit, (page) => shown((tab = page)))
      assert.deepEqual([...new Set(world.problems.slice(seen))], [], 'The browser reported a problem')
      if (process.env.MIGHTY_QA_TIMES) console.log(`${world.engine} ${Math.round(performance.now() - began)} ms  ${name}`)
    } catch (error) {
      failures.push(name)
      console.error(`${world.engine} FAILED  ${name}\n  ${String(error.stack ?? error).split('\n').slice(0, 14).join('\n  ')}\n  Last calls: ${world.calls.join('\n    ')}`)
      await world.shot(tab ?? kit.page, 'failed-' + name.replace(/\W+/g, '-').slice(0, 60))?.catch(() => {})
      if (kit === world) await tab?.context().close().catch(() => {})
    }
    // Told here with the case it belongs to.
    world.problems.length = seen
  }
  if (failures.length) throw new Error(`${world.engine}: ${failures.length} of ${run.length} cases failed`)
  return run.length
}
