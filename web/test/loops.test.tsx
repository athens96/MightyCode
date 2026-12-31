// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { act, cleanup, screen, waitFor, within } from '@testing-library/react'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { openDesk } from './render'
import en from '../../locales/en.json'
import { t, w } from '../src/i18n'
import { loop, loopReason } from '../src/loopData'

const limits = { maxIterations: 10, maxCostUsd: 5, maxMinutes: 360 }
const draft = {
  id: 'draft-1',
  goal: 'Check sync',
  workspaceId: 'w1',
  limits,
  criteria: [
    { id: 'c1', text: 'App checks', status: 'pending', level: 'L2' },
    { id: 'c2', text: 'Type checks', status: 'pending', level: 'L1' },
  ],
}
const startedAt = '2026-12-16T06:00:00Z'
const running = {
  ...draft,
  id: 'loop',
  paneId: 's1',
  title: 'Sync',
  state: 'running',
  phase: 'verify',
  costUsd: 0.3,
  workspace: 'Atlas',
  iterations: [
    { runId: 'run', n: 1, outcome: 'failed', startedAt, failed: ['c1'], changedFiles: 1, added: 10, removed: 1 },
  ],
}
const rounds = {
  rounds: {
    run: {
      runId: 'run',
      asked: 'verify locally',
      said: [{ text: 'Analyzed' }],
      plan: [],
      answer: 'Found a problem',
      files: [{ path: 'src/main.ts', status: 'M' }],
      more: 0,
      checks: [{ id: 'c1', passed: false, summary: '2 tests failed', durationMs: 30 }],
      live: false,
    },
  },
}
afterEach(cleanup)
async function setup(
  options: { enabled?: boolean; readonly?: boolean; empty?: boolean; rows?: unknown[]; capabilities?: string[]; draft?: object } = {},
) {
  const posts: unknown[] = []
  let rows: unknown[] = options.rows ?? (options.empty ? [] : [running])
  const { user } = await openDesk(
    (_, method, path, body) => {
      if (method === 'POST') {
        const { input } = z.object({ actionId: z.uuidv4(), input: z.unknown() }).parse(body)
        posts.push([path, input])
        if (path === '/m1/loops/draft') return { ...draft, ...options.draft }
        if (path.endsWith('/point')) {
          const point = { ...taught.nextLoopPoint, state: (input as { save: boolean }).save ? 'saved' : 'dropped' }
          rows = [{ ...(rows[0] as object), nextLoopPoint: point }]
          return rows[0]
        }
        const state = path.endsWith('/stop') ? 'stopped' : path.endsWith('/pause') ? 'paused' : 'running'
        rows = [{ ...running, state }]
        return rows[0]
      }
      if (path.endsWith('/state')) return { ...fixture.state, loopsRevision: posts.length }
      if (path === '/m1/loops') return { enabled: options.enabled ?? true, loops: rows }
      if (path.endsWith('/rounds')) return rounds
      throw Error('Unexpected request')
    },
    { ...fixture.info.access, execute: !options.readonly },
    options.capabilities,
  )
  if (options.enabled !== false) await user.click(screen.getByText(t('loop.ui.tab')))
  return { user, posts }
}
test('a reviewed loop starts once with chosen ids and reduced limits', async () => {
  const { user, posts } = await setup({ empty: true })
  await user.click(await screen.findByText(en['loop.ui.startButton']))
  const button = await screen.findByRole('button', { name: w('draft') })
  expect(button.matches(':disabled')).toBe(true)
  await user.type(screen.getByLabelText(en['loop.ui.create.goal']), draft.goal)
  await user.click(button)
  const start = await screen.findByText(en['loop.ui.create.start'])
  const count = screen.getByRole('spinbutton', { name: new RegExp(en['loop.ui.create.maxIterations']) })
  await user.clear(count)
  await user.type(count, '11')
  expect(start.matches(':disabled')).toBe(true)
  expect(screen.getByText(w('loopLimitError'))).toBeTruthy()
  await user.clear(count)
  await user.type(count, '3')
  await user.click(screen.getByRole('checkbox', { name: /App checks/ }))
  expect(start.matches(':disabled')).toBe(true)
  await user.click(screen.getByRole('checkbox', { name: /Type checks/ }))
  await user.dblClick(start)
  await screen.findAllByText('Found a problem')
  expect(posts).toEqual([
    ['/m1/loops/draft', { workspaceId: 'w1', goal: draft.goal }],
    [
      '/m1/loops/start',
      {
        workspaceId: 'w1',
        goal: draft.goal,
        draftId: draft.id,
        agent: 'claude',
        criteria: ['c2'],
        limits: { ...limits, maxIterations: 3 },
        improve: { lenses: ['security', 'correctness', 'performance', 'ux'], rounds: 1 },
        judge: 'auto',
        propose: 'ask',
      },
    ],
  ])
})
// MC-578: what happens after the checks pass is chosen in the browser as on the computer.
async function review(options: Parameters<typeof setup>[0]) {
  const { user, posts } = await setup({ empty: true, ...options })
  await user.click(await screen.findByText(en['loop.ui.startButton']))
  await user.type(await screen.findByLabelText(en['loop.ui.create.goal']), draft.goal)
  await user.click(screen.getByRole('button', { name: w('draft') }))
  const start = await screen.findByText(en['loop.ui.create.start'])
  const send = async () => {
    await user.click(start)
    await waitFor(() => expect(posts).toHaveLength(2))
    return (posts[1] as [string, object])[1]
  }
  return { user, send }
}
test('a loop’s improvement is chosen before it starts', async () => {
  const { user, send } = await review({ draft: { usedPoints: [{ id: 'e0', text: 'When the build breaks\n→ read the log' }] } })
  await user.selectOptions(screen.getByTestId('loop-create-judge'), 'codex')
  await user.selectOptions(screen.getByTestId('loop-create-propose'), 'auto')
  await user.type(screen.getByTestId('loop-create-rubric'), ' Easy to find ')
  await user.click(screen.getByTestId('loop-create-lens-security'))
  await user.selectOptions(screen.getByTestId('loop-create-improve-rounds'), '2')
  const points = within(screen.getByTestId('loop-create-points'))
  expect(points.getByText(/read the log/)).toBeTruthy()
  await user.click(points.getByRole('checkbox'))
  expect(await send()).toMatchObject({
    improve: { lenses: ['correctness', 'performance', 'ux'], rounds: 2 },
    judge: 'codex',
    propose: 'auto',
    rubric: 'Easy to find',
    usePoints: false,
  })
})
test('a loop may start with no improvement at all', async () => {
  const { user, send } = await review({})
  expect(screen.queryByTestId('loop-create-points')).toBeNull()
  await user.type(screen.getByTestId('loop-create-rubric'), 'Easy to find')
  await user.selectOptions(screen.getByTestId('loop-create-judge'), 'off')
  await user.selectOptions(screen.getByTestId('loop-create-propose'), 'off')
  await user.selectOptions(screen.getByTestId('loop-create-improve-rounds'), '0')
  const input = await send()
  expect(input).toMatchObject({ improve: null, judge: 'off' })
  for (const left of ['propose', 'rubric', 'usePoints']) expect(input).not.toHaveProperty(left)
})
test('an older app is asked for no improvement it would refuse', async () => {
  const { send } = await review({
    capabilities: fixture.info.capabilities.filter((name) => name !== 'loopImprove'),
    draft: { usedPoints: [{ id: 'e0', text: 'When' }] },
  })
  for (const id of ['loop-create-review', 'loop-create-after', 'loop-create-points']) expect(screen.queryByTestId(id)).toBeNull()
  const input = await send()
  for (const left of ['improve', 'judge', 'propose', 'usePoints']) expect(input).not.toHaveProperty(left)
})
const row = async () => within(await screen.findByTestId('sidebar-loops')).getByText('Sync')

test.each([true, false])('a loop offers only live requests within the browser rights (respond=%s)', async (respond) => {
  const session = { ...fixture.state.sessions[0]!, pendingPermissions: 1, computerPermissions: 1 }
  const { user } = await openDesk((_, __, path) => {
    if (path.endsWith('/state')) return { ...fixture.state, sessions: [session] }
    if (path === '/m1/loops') return { enabled: true, loops: [running] }
    if (path.endsWith('/rounds')) return rounds
    throw Error('Unexpected request')
  }, { ...fixture.info.access, respond })
  await user.click(screen.getByText(t('loop.ui.tab')))
  await user.click(await row())
  await screen.findByTestId('loop-detail')
  const count = t('myWork.computer', { count: respond ? '1' : '2' })
  const panel = within(document.querySelector<HTMLElement>('.detail')!)
  expect(panel.getByText(count)).toBeTruthy()
  expect(!!panel.queryByText(w('viewRequest'))).toBe(respond)
  await act(async () => window.dispatchEvent(new Event('offline')))
  expect(panel.queryByText(w('viewRequest'))).toBeNull()
  expect(panel.queryByText(count)).toBeNull()
})
test('turns stay connected to checks and files, stop requires confirmation and removes all controls', async () => {
  const { user, posts } = await setup()
  await user.click(await row())
  expect((await screen.findAllByText(/2 tests failed/)).length).toBeGreaterThan(0)
  expect(screen.getByTestId('loop-round-file').textContent).toContain('src/main.ts')
  const note = screen.getByTestId('loop-note-input')
  await user.type(note, 'Fix the parser')
  await user.click(screen.getByText(en['loop.ui.notes.send']))
  const click = async (verb: 'pause' | 'resume' | 'stop') => {
    const button = await screen.findByTestId('loop-' + verb)
    await waitFor(() => expect(button.matches(':disabled')).toBe(false))
    await user.click(button)
  }
  await waitFor(() => expect(posts).toHaveLength(1))
  await click('pause')
  await click('resume')
  await click('stop')
  expect(posts).toHaveLength(3)
  await user.click(screen.getByText(w('confirm')))
  await waitFor(() => expect(screen.queryByTestId('loop-note-input')).toBeNull())
  expect(screen.queryByTestId('loop-resume')).toBeNull()
  expect(posts).toEqual(
    ['note', 'pause', 'resume', 'stop'].map((key) => [
      '/m1/loops/loop/' + key,
      key === 'note' ? { text: 'Fix the parser' } : {},
    ]),
  )
})
test('the feature switch hides the list and disables creation', async () => {
  const { posts } = await setup({ enabled: false })
  // As in the app's own window: loops switched off have no tab.
  await waitFor(() => expect(screen.queryByText(t('loop.ui.tab'))).toBeNull())
  expect(screen.queryByText('Sync')).toBeNull()
  expect(screen.queryByTestId('sidebar-start-loop')).toBeNull()
  expect(posts).toHaveLength(0)
})
test('readers can see results but cannot start or control work', async () => {
  const { user, posts } = await setup({ readonly: true })
  expect(await screen.findByText(w('lockedHelp'))).toBeTruthy()
  await user.click(await row())
  await screen.findAllByText(/2 tests failed/)
  for (const id of ['sidebar-start-loop', 'loop-stop', 'loop-pause', 'loop-note-input'])
    expect(screen.getByTestId(id).matches(':disabled'), id).toBe(true)
  expect(posts).toHaveLength(0)
})
// What a loop looks like once it ended, from an app that tells everything the report shows.
const guard = { protectedFiles: 3, touched: [], testsAtStart: 10, testsNow: 12, skipsAdded: 0, flags: [] }
const finished = [
  { ...running, id: 'passed', title: 'Passed loop', state: 'passed', phase: 'done', stopReason: 'passed', bot: 'sync', guard },
  { ...running, id: 'failed', title: 'Failed loop', state: 'failed', phase: 'done', stopReason: 'maxIterations', bot: 'sync', guard },
  { ...running, id: 'completed', title: 'Completed loop', state: 'stopped', phase: 'done', stopReason: 'person', completedAt: startedAt, guard },
]
test('a finished loop keeps its state and offers nothing only the computer may do', async () => {
  const { user } = await setup({ rows: finished })
  for (const [title, chip] of [
    ['Passed loop', en['loop.ui.state.passed']],
    ['Failed loop', en['loop.ui.state.failed']],
    ['Completed loop', en['loop.ui.state.stopped']],
  ] as const) {
    await user.click(within(await screen.findByTestId('sidebar-loops')).getByText(title))
    expect((await screen.findByTestId('loop-detail-state')).textContent).toContain(chip)
    for (const id of ['loop-copy-report', 'loop-forget', 'loop-delete', 'loop-discard', 'loop-continue', 'loop-pause', 'loop-resume', 'loop-stop', 'sidebar-loops-select'])
      expect(screen.queryByTestId(id), title + ' ' + id).toBeNull()
    const names = screen.getAllByRole('button').map((button) => button.textContent)
    for (const key of ['loop.ui.detail.merge', 'loop.ui.detail.closeLoop', 'loop.ui.action.discard', 'loop.ui.action.complete'] as const)
      expect(names, title + ' ' + key).not.toContain(en[key])
  }
})
test('an older app’s loop leaves out what it does not tell', async () => {
  const { user } = await setup({ rows: [{ ...running, state: 'passed', stopReason: 'passed' }] })
  await user.click(await row())
  await screen.findByTestId('loop-detail-state')
  expect(screen.queryByTestId('loop-stat-guard')).toBeNull()
  expect(screen.queryByTestId('loop-detail-review')).toBeNull()
})
// MC-573: a better way another agent saw waits for the person's word.
const proposal = {
  id: 'p1',
  stage: 'direction',
  round: 0,
  at: startedAt,
  title: 'Show the state first',
  why: 'People open it to see what is running',
  change: 'Move the state above the list',
  others: ['Send a notification instead'],
  sources: [{ name: 'OpenHands', url: 'https://example.com/openhands', lesson: 'keeps the state on top' }],
  status: 'waiting',
}
const asking = {
  ...running,
  state: 'paused',
  pauseReason: 'proposal',
  proposals: { autoAccept: false, items: [proposal], asks: [{ stage: 'direction', round: 0, at: startedAt, outcome: 'found', agent: 'codex' }] },
}
test.each([
  ['accept', { proposalId: 'p1', accept: true }],
  ['decline', { proposalId: 'p1', accept: false }],
  ['auto', { auto: true }],
])('a proposed direction waits for the person’s word (%s)', async (button, input) => {
  const { user, posts } = await setup({ rows: [asking] })
  await user.click(await row())
  const card = within(await screen.findByTestId('loop-proposals'))
  for (const words of [proposal.title, proposal.why, proposal.change, 'Send a notification instead', 'OpenHands'])
    expect(card.getByText(words)).toBeTruthy()
  expect(card.getByTestId('loop-proposal-waiting').textContent).toContain('Codex')
  await user.click(card.getByTestId('loop-proposal-' + button))
  await waitFor(() => expect(posts).toEqual([['/m1/loops/loop/proposal', input]]))
})
test('an older app’s proposal can be read but not answered', async () => {
  const { user } = await setup({ rows: [asking], capabilities: fixture.info.capabilities.filter((name) => name !== 'loopProposals') })
  await user.click(await row())
  const card = within(await screen.findByTestId('loop-proposals'))
  expect(card.getByText(proposal.title)).toBeTruthy()
  for (const button of ['accept', 'decline', 'auto']) expect(card.queryByTestId('loop-proposal-' + button)).toBeNull()
})
// MC-578: what a finished loop taught is kept for the next ones, edited first if the person likes, or dropped.
const taught = {
  ...running,
  state: 'passed',
  stopReason: 'passed',
  usedPoints: [{ id: 'e0', text: 'When the build breaks' }],
  nextLoopPoint: {
    at: startedAt,
    state: 'proposed',
    situation: 'When a test needs a port',
    action: 'Ask the system for a free one',
    agent: 'codex',
    evidence: [{ kind: 'criterion', n: 1, criterion: 'c1', text: 'App checks', times: 2 }],
  },
}
test('a finished loop’s point is edited and saved', async () => {
  const { user, posts } = await setup({ rows: [taught] })
  await user.click(await row())
  const card = within(await screen.findByTestId('loop-points'))
  for (const words of ['When a test needs a port', 'Ask the system for a free one', 'When the build breaks']) expect(card.getByText(words)).toBeTruthy()
  await user.click(card.getByTestId('loop-point-edit'))
  const action = card.getByTestId('loop-point-action')
  await user.clear(action)
  expect(card.getByTestId('loop-point-save').matches(':disabled')).toBe(true)
  await user.type(action, ' Use port 0 ')
  await user.click(card.getByTestId('loop-point-save'))
  await waitFor(() => expect(posts).toEqual([['/m1/loops/loop/point', { save: true, situation: 'When a test needs a port', action: 'Use port 0' }]]))
  await screen.findByText(en['loop.ui.point.chip.saved'])
  for (const button of ['save', 'edit', 'drop']) expect(screen.queryByTestId('loop-point-' + button)).toBeNull()
})
test('a finished loop’s point is dropped', async () => {
  const { user, posts } = await setup({ rows: [{ ...taught, usedPoints: [] }] })
  await user.click(await row())
  await user.click(await screen.findByTestId('loop-point-drop'))
  await waitFor(() => expect(posts).toEqual([['/m1/loops/loop/point', { save: false }]]))
  await waitFor(() => expect(screen.queryByTestId('loop-points')).toBeNull())
})
test('a point is read but not answered without the right to run work, and not offered by an older app', async () => {
  const { user } = await setup({ rows: [taught], readonly: true })
  await user.click(await row())
  await screen.findByTestId('loop-points')
  for (const button of ['save', 'edit', 'drop']) expect(screen.getByTestId('loop-point-' + button).matches(':disabled')).toBe(true)
  cleanup()
  const older = await setup({ rows: [taught], capabilities: fixture.info.capabilities.filter((name) => name !== 'loopImprove') })
  await older.user.click(await row())
  await screen.findByTestId('loop-detail-state')
  expect(screen.queryByTestId('loop-points')).toBeNull()
})
test('control characters in a loop are written out', async () => {
  const { user } = await setup({ rows: [{ ...running, title: 'Sync \u202Egpj.exe', goal: 'Check \u2066sync' }] })
  await user.click(await screen.findByText('Sync \\u202Egpj.exe'))
  await screen.findByTestId('loop-detail')
  expect(document.body.textContent).toContain('\\u2066')
  expect(document.body.textContent).not.toMatch(/[\u202a-\u202e\u2066-\u2069]/)
})
test('the host decides the reason a loop finished', () => {
  for (const stopReason of ['passed', 'maxIterations', 'sameFailure', 'person']) {
    const item = loop.parse({ ...running, state: 'failed', stopReason })
    expect(loopReason(item)).toBe(t('loop.ui.stop.' + stopReason))
  }
})
