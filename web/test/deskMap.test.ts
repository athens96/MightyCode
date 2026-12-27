import { expect, test } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { composerState, settingRows, shellOf, sidebarWorkspaces } from '../src/deskMap'
import { t, w } from '../src/i18n'
import { state } from '../src/protocol'
import { detail } from '../src/sessions'

// MC-524: a computer's reply in the shapes the desktop's sidebar and input box read.
const base = fixture.state.sessions[0]!
const row = { tone: 'idle', settled: true, beta: false, meta: '· 3m', agent: 'claude', agentLabel: 'Claude' }
const reply = (sessions: object[]) => state.parse({ ...fixture.state, workspaces: [{ id: 'w1', name: 'Atlas' }, { id: 'w2', name: 'Pluto' }], sessions })
const pane = (id: string, more: object = {}, over: object = {}) => ({ ...base, id, title: id, status: 'idle', pendingQuestions: 0, row: { ...row, ...more }, ...over })

test('a delegated child stands under its parent, also from another workspace, and one without its parent on its own', () => {
  const data = reply([
    pane('parent'),
    pane('child', { child: { parent: 'parent', word: 'Done', tone: 'done' } }, { workspaceId: 'w2' }),
    pane('grandchild', { child: { parent: 'child', word: 'Running', tone: 'run' } }),
    pane('orphan', { child: { parent: 'unseen', word: 'Done', tone: 'done' } }),
  ])
  const [atlas, pluto] = sidebarWorkspaces(data, new Set())
  expect(atlas!.items!.map((item) => [item.id, item.depth])).toEqual([['parent', 0], ['child', 1], ['grandchild', 1], ['orphan', 0]])
  expect(atlas!.items![1]).toMatchObject({ stateWord: 'Done', stateTone: 'done' })
  expect(pluto!.items).toEqual([])
  expect(sidebarWorkspaces(data, new Set(['w1']))[0]).toMatchObject({ expanded: false, items: undefined })
})

test('panes that name each other as parent do not loop', () => {
  const data = reply([pane('a', { child: { parent: 'b', word: '', tone: 'run' } }), pane('b', { child: { parent: 'a', word: '', tone: 'run' } })])
  expect(sidebarWorkspaces(data, new Set())[0]!.items).toEqual([])
})

test('a fork names its source only when this browser sees it, and text from the computer is written out', () => {
  const data = reply([pane('a', {}, { title: 'x\u202Ey' }), pane('b', { forkedFrom: 'a' }), pane('c', { forkedFrom: 'unseen' })])
  const [a, b, c] = shellOf(data, undefined, new Set()).panes
  expect(a!.title).toBe('x\\u202Ey')
  expect(b!.forkedFrom).toEqual({ paneId: 'a', title: 'x\\u202Ey' })
  expect(c!.forkedFrom).toBeUndefined()
})

test('an app from before the row still draws a pane by its state; a row this page cannot read counts as none', () => {
  const { row: _, ...older } = pane('s', {}, { status: 'error' })
  for (const data of [reply([older]), reply([{ ...older, row: { tone: 'purple' } }])]) {
    const [shown] = shellOf(data, undefined, new Set()).panes
    expect(shown).toMatchObject({ tone: 'err', agentLabel: base.provider })
  }
})

test('workspace badges and pane labels reflect browser response rights, including computer-only decisions', () => {
  const mixed = pane('s', { tone: 'wait', wait: 'Unfiltered total' }, {
    pendingQuestions: 2, pendingPermissions: 2, computerPermissions: 1, hostOnly: true,
  })
  const data = reply([mixed])
  for (const respond of [true, false]) {
    const shell = shellOf(data, undefined, new Set(), { respond })
    const counts = { questions: respond ? 2 : 0, permissions: respond ? 1 : 0 }
    expect(shell.entry).toMatchObject(counts)
    expect(shell.workspaces[0]?.counts).toMatchObject(counts)
    expect(shell.panes[0]?.wait).toBe(respond ? t('myWork.requests', { count: '3' }) : t('myWork.computer', { count: '5' }))
  }
  const away = shellOf(data, undefined, new Set(), { connected: false })
  expect(away.entry).toMatchObject({ questions: 0, permissions: 0 })
  expect(away.panes[0]?.wait).toBeUndefined()
})

const settings = {
  editable: true,
  model: 'gpt-5',
  permissionMode: 'manual',
  options: { models: [{ id: 'gpt-5', label: 'GPT-5' }, { id: 'mini', label: 'Mini' }], permissionModes: [{ id: 'manual', label: 'Ask' }] },
}
const open = (over: object = {}) =>
  detail.parse({ protocol: 1, revision: 1, session: { ...base, status: 'idle' }, entries: [], permissions: [], queued: [], ...over })
const free = { text: '', free: true, stopping: false }

test('the round button sends, queues or stops as the desktop decides it', () => {
  const running = open({ session: { ...base, status: 'running' }, queued: [{ id: 'q', text: 'next\u202E' }] })
  const primary = (data: ReturnType<typeof open>, writing: typeof free) => {
    const made = composerState(data, writing)
    return [made.primary, made.primaryEnabled]
  }
  expect(primary(open(), free)).toEqual(['send', false])
  expect(primary(open(), { ...free, text: 'go' })).toEqual(['send', true])
  expect(primary(open(), { ...free, text: 'go', free: false })).toEqual(['send', false])
  expect(primary(running, free)).toEqual(['stop', true])
  expect(primary(running, { ...free, stopping: true })).toEqual(['stop', false])
  expect(primary(running, { ...free, text: 'go' })).toEqual(['queue', true])
  const { queue, attachmentsAllowed, worktree, worktreeAgents } = composerState(running, free)
  expect(queue.items[0]!.text).toBe('next\\u202E')
  expect(queue.remote).toEqual({ actions: false })
  expect([attachmentsAllowed, worktree, worktreeAgents]).toEqual([false, false, []])
})

test('the pills say the app’s words, an older app’s choices, or nothing', () => {
  expect(composerState(open(), free).pills).toBeNull()
  expect(composerState(open({ settings }), free).pills).toMatchObject({ model: 'GPT-5', permission: 'Ask', showsEffort: false })
  const composer = { model: 'Opus', permission: 'Plan', unlocked: false, showsEffort: true, effort: 'High', showsFast: true, fast: true, contextPercent: 12 }
  // Seen, never changed here.
  expect(composerState(open({ settings, composer }), free).pills).toMatchObject({ model: 'Opus', effort: 'High', effortEnabled: false, fast: true, fastEnabled: false, contextPercent: 12 })
  expect(composerState(open({ composer: { model: 4 } }), free).pills).toBeNull()
})

test('a menu row asks for its own choice; a locked pane’s rows are off and say why', () => {
  const { rows, asks } = settingRows(open({ settings }), 'model', true, 'Effort')
  expect(rows.map((row) => row.kind)).toEqual(['header', 'choice', 'choice'])
  expect(asks).toEqual([undefined, undefined, { model: 'mini' }])
  const full = settingRows(open({ settings: { ...settings, permissionMode: 'fullAccess' } }), 'options', true, 'Effort').rows
  expect(full.every((row) => row.kind !== 'choice' || !row.enabled)).toBe(true)
  expect(full.at(-1)).toEqual({ kind: 'note', text: w('fullAccessDesktop') })
  expect(settingRows(open({ settings }), 'permission', false, 'Effort').rows.some((row) => row.kind === 'choice' && row.enabled)).toBe(false)
})
