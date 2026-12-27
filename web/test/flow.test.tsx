// @vitest-environment jsdom
import { Suspense } from 'react'
import { afterEach, beforeAll, expect, test, vi } from 'vitest'
import { act, cleanup, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import FlowView from '../src/Flow'
import { flow, flowWords, type Flow } from '../src/flowData'
import { translate, visible } from '../src/deskPage'
import { FlowHost, localCalls } from '../src/flowHost'
import { loadSize, saveSize } from '../src/flowStubs/panelSize'
import { language, t, w } from '../src/i18n'
import { flowReply, titles } from './flowFixture'
import { roomForDiagram } from './flowSetup'
import { deskWords, openDesk } from './render'

beforeAll(() => roomForDiagram())
afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

const wire = () => JSON.parse(JSON.stringify(flowReply)) as Record<string, any>
const parsed = () => flow.parse(wire())

test('the parser takes the host reply and keeps its inner shapes', () => {
  const reply = parsed()
  expect(reply.revision).toBe(7)
  expect(reply.trimmed).toBe(0)
  expect(reply.session.graphRuns?.map((run) => run.id)).toEqual(['run-1', 'run-2'])
  expect(reply.mighty.blocks['5:run-1:request']?.title).toBe(titles.request1)
  expect(reply.mighty.inputs?.progress?.['run-2']?.rows).toHaveLength(3)
  // An older host leaves out the parts it has no data for.
  const bare = wire()
  delete bare.mighty.older
  bare.mighty.inputs = null
  bare.mighty.timeline = null
  expect(flow.parse(bare).mighty).toMatchObject({ older: [], inputs: null, timeline: null })
})

test.each<[string, (reply: Record<string, any>) => void]>([
  ['another protocol', (reply) => (reply.protocol = 2)],
  ['no revision', (reply) => delete reply.revision],
  ['a session without an id', (reply) => delete reply.session.id],
  ['runs that are not a list', (reply) => (reply.session.graphRuns = {})],
  ['no model', (reply) => delete reply.mighty],
  ['blocks that are not a record', (reply) => (reply.mighty.blocks = [])],
  ['a trimmed count that is not a number', (reply) => (reply.trimmed = '2')],
])('the parser refuses %s', (_, spoil) => {
  const reply = wire()
  spoil(reply)
  expect(flow.safeParse(reply).success).toBe(false)
})

async function showFlow(reply: Flow = parsed()) {
  const shown = render(
    <Suspense fallback={<p>loading</p>}>
      <FlowView paneId="pane-1" reply={reply} language="ko" />
    </Suspense>,
  )
  await screen.findByTestId('mighty-diagram', {}, { timeout: 15000 })
  return shown
}

test('the flow draws the desktop diagram: requests, sub-agents and the result by their titles', { timeout: 30000 }, async () => {
  await showFlow()
  for (const title of [titles.request1, titles.agent1, titles.agent2, titles.result1, titles.request2, titles.agent3, titles.task]) {
    expect((await screen.findAllByText(title)).length).toBeGreaterThan(0)
  }
  // The progress panel and the session log of the role view, and the bar's diagram | timeline switch.
  expect(screen.getByTestId('mighty-progress-count').textContent).toBe('1/3')
  expect(screen.getByTestId('mighty-log-status-pane-1').getAttribute('aria-label')).toBe('실행 중 · 에이전트 1 · 명령 1')
  expect(screen.getByTestId('mighty').dataset.presentation).toBe('diagram')
})

test('the timeline switch and the folded log are drawn in this tab only', async () => {
  const user = userEvent.setup()
  await showFlow()
  // The desktop's own words, from the flow's catalogue.
  const ko = translate((await import('virtual:flow-labels/ko')).default)
  const fold = await screen.findByTestId('mighty-log-toggle-pane-1')
  expect(fold.getAttribute('aria-expanded')).toBe('true')
  await user.click(fold)
  expect((await screen.findByTestId('mighty-log-toggle-pane-1')).getAttribute('aria-expanded')).toBe('false')
  const bar = screen.getByRole('group', { name: ko('graph.view.switch') })
  await user.click(within(bar).getByText(ko('graph.view.timeline')))
  expect(screen.getByTestId('mighty').dataset.presentation).toBe('timeline')
  expect((await screen.findAllByText(titles.request2)).length).toBeGreaterThan(0)
  await user.click(within(bar).getByText(ko('graph.view.diagram')))
  expect(screen.getByTestId('mighty').dataset.presentation).toBe('diagram')
})

test('the shim answers every call in the page, never throws, and only the look calls change anything', async () => {
  const host = new FlowHost('pane-1', translate({}))
  host.show(parsed())
  const before = host.store.getState()
  const open = vi.spyOn(window, 'open').mockImplementation(() => null)
  const acting = [
    'openInEditor', 'paneFork', 'runChanges', 'runChangesRuns', 'runChangesHunks', 'runChangesHunk', 'runChangesRevert',
    'mightyCheckpointDiff', 'mightyImages', 'verifyState', 'mightyOpenDashboard', 'mightyLoadOlder',
    'activityOutput', 'answerPreview', 'imageBase', 'shellBlockRun', 'log', 'resyncSnapshot', 'somethingNew',
  ]
  for (const method of acting) {
    expect(() => host.bridge.call(method, { paneId: 'pane-1', path: '/etc/passwd' })).not.toThrow()
    await expect(host.bridge.call(method, { paneId: 'pane-1' })).resolves.toBeNull()
  }
  expect(host.store.getState()).toBe(before)
  for (const method of ['auditCopy', 'verifyRun']) await expect(host.bridge.call(method, {})).rejects.toThrow()
  expect(open).not.toHaveBeenCalled()

  await host.bridge.call('mightySaveSize', { paneId: 'pane-1', nodeId: '5:run-1:result', target: 'result', width: 500, height: 400 })
  await host.bridge.call('mightyLogCollapsed', { paneId: 'pane-1', collapsed: true })
  await host.bridge.call('mightySetPresentation', { paneId: 'pane-1', mode: 'timeline' })
  const pane = host.store.getState().snapshot?.sessions[0]
  expect(pane).toMatchObject({ graphResultSize: { width: 500, height: 400 }, graphViewMode: 'timeline', flowLogCollapsed: true })
  expect(host.store.getState().mighty['pane-1']?.inputs?.log?.collapsed).toBe(true)
  // A new reply from the computer keeps what this tab chose.
  host.show(parsed())
  expect(host.store.getState().snapshot?.sessions[0]).toMatchObject({ graphViewMode: 'timeline', flowLogCollapsed: true })
  expect(localCalls).toContain('openUrl')
})

test('a link opens only a web address, in a new tab cut off from this page', async () => {
  const open = vi.spyOn(window, 'open').mockImplementation(() => null)
  const user = userEvent.setup()
  const start = window.location.href
  await showFlow()
  const result = (await screen.findAllByText(titles.result1))[0]!.closest<HTMLElement>('[data-block-id]')!
  // The desktop's Markdown draws a script address as plain words and a file address as a file name; neither does anything here.
  const inert = within(result).getByText((_, element) => element?.tagName === 'P' && /^Run this/.test(element.textContent ?? ''))
  expect(inert.querySelector('[data-url]')).toBeNull()
  for (const target of [inert, within(result).getByText('open this (/etc/passwd)')]) {
    await user.click(target)
    await act(async () => {})
  }
  expect(open).not.toHaveBeenCalled()
  expect(window.location.href).toBe(start)
  await user.click(within(result).getByText('the guide'))
  await act(async () => {})
  expect(open).toHaveBeenCalledExactlyOnceWith('https://example.com/guide', '_blank', 'noopener,noreferrer')
  expect(window.location.href).toBe(start)
})

test('a computer with the flow shows it first, and the switch keeps the composer in both views', async () => {
  const session = fixture.state.sessions[0]!
  const detail = { protocol: 1, revision: session.revision, session, entries: [{ id: 'e1', kind: 'assistant', text: 'bubble text', timestamp: session.updatedAt }], permissions: [], queued: [] }
  const reads: string[] = []
  const { user } = await openDesk(
    (_, method, path) => {
      if (method === 'POST') throw new Error('unexpected command')
      reads.push(path)
      if (path === '/m1/state') return fixture.state
      if (path === '/m1/sessions/s1') return detail
      if (path === '/m1/sessions/s1/mighty') return { ...wire(), revision: session.revision, session: { ...wire().session, id: 's1' }, trimmed: 2 }
      throw new Error('unexpected read ' + path)
    },
    fixture.info.access,
    [...fixture.info.capabilities, 'flow'],
  )
  await user.click(screen.getByText(session.title))
  const views = await screen.findByRole('group', { name: w('viewSwitch') })
  expect(within(views).getByText(w('flowView')).closest('button')?.getAttribute('aria-pressed')).toBe('true')
  await screen.findByTestId('mighty-diagram')
  expect(screen.getByText(t('flowTrimmed', { count: '2' }))).toBeTruthy()
  expect(await screen.findByRole('textbox', { name: deskWords('composer.input.name') })).toBeTruthy()
  expect(screen.queryByText('bubble text')).toBeNull()
  await user.type(screen.getByRole('textbox'), 'keep this')
  await user.click(within(views).getByText(w('chatView')))
  expect(await screen.findByText('bubble text')).toBeTruthy()
  expect(screen.queryByTestId('mighty-diagram')).toBeNull()
  expect(screen.getByRole('textbox')).toHaveProperty('value', 'keep this')
  await user.click(within(views).getByText(w('flowView')))
  await screen.findByTestId('mighty-diagram')
  expect(screen.getByRole('textbox')).toHaveProperty('value', 'keep this')
  expect(reads).toContain('/m1/sessions/s1/mighty')
})

/** A computer whose pane shows the diagram: `later` holds back the timeline's reply. */
async function openLook(capabilities: string[], later: Promise<void> = Promise.resolve(), spoil = false) {
  const session = fixture.state.sessions[0]!
  const { Failure } = await import('../src/protocol')
  const reads: string[] = []
  const opened = await openDesk(
    async (_, __, path) => {
      if (path === '/m1/state') return fixture.state
      if (path === '/m1/sessions/s1') return { protocol: 1, revision: session.revision, session, entries: [], permissions: [], queued: [] }
      if (!path.startsWith('/m1/sessions/s1/mighty')) throw new Error('unexpected read ' + path)
      reads.push(path)
      const reply = wire()
      const asked = path.split('?view=')[1]
      reply.revision = session.revision
      reply.session = { ...reply.session, id: 's1', graphViewMode: asked ?? 'diagram' }
      if (asked === 'timeline') {
        await later
        if (spoil) throw new Failure('failed')
      } else reply.mighty.timeline = null
      return reply
    },
    fixture.info.access,
    [...fixture.info.capabilities, ...capabilities],
  )
  await opened.user.click(screen.getByText(session.title))
  await screen.findByTestId('mighty-diagram')
  return { ...opened, reads }
}
const deskLook = async () => translate((await flowWords(language)).default)
const looks = (words: (key: string) => string) => screen.queryByRole('group', { name: words('graph.view.switch') })

test('the timeline is asked for when it is chosen, and never looks empty while it is on its way (MC-538)', async () => {
  const words = await deskLook()
  const answer = Promise.withResolvers<void>()
  const { user, reads } = await openLook(['flow', 'flowTimeline'], answer.promise)
  expect(reads).toEqual(['/m1/sessions/s1/mighty'])
  await user.click(within(looks(words)!).getByText(words('graph.view.timeline')))
  expect(reads).toEqual(['/m1/sessions/s1/mighty', '/m1/sessions/s1/mighty?view=timeline'])
  const timeline = await screen.findByTestId('mighty-timeline')
  expect(within(timeline).getByRole('status').textContent).toBe(words('graph.rollUp.loading'))
  await act(async () => answer.resolve())
  expect((await within(timeline).findAllByText(titles.request1)).length).toBeGreaterThan(0)
  expect(within(timeline).queryByText(words('graph.rollUp.loading'))).toBeNull()
  // The conversation and back: the view chosen in this tab is still the one asked for and drawn.
  const views = screen.getByRole('group', { name: w('viewSwitch') })
  await user.click(within(views).getByText(w('chatView')))
  await user.click(within(views).getByText(w('flowView')))
  expect((await within(await screen.findByTestId('mighty-timeline')).findAllByText(titles.request1)).length).toBeGreaterThan(0)
  await user.click(within(looks(words)!).getByText(words('graph.view.diagram')))
  await screen.findByTestId('mighty-diagram')
  expect(reads.at(-1)).toBe('/m1/sessions/s1/mighty?view=diagram')
})

test('a timeline that cannot be read says so and can be asked for again', async () => {
  const words = await deskLook()
  const { user, reads } = await openLook(['flow', 'flowTimeline'], undefined, true)
  await user.click(within(looks(words)!).getByText(words('graph.view.timeline')))
  expect(await screen.findByText(w('failed'))).toBeTruthy()
  expect(screen.queryByTestId('mighty')).toBeNull()
  await user.click(screen.getByText(w('tryAgain')))
  expect(reads.filter((path) => path.endsWith('?view=timeline'))).toHaveLength(2)
})

test('a computer that sends only its own view has nothing to switch to', async () => {
  const words = await deskLook()
  const { reads } = await openLook(['flow'])
  expect(looks(words)).toBeNull()
  expect(reads).toEqual(['/m1/sessions/s1/mighty'])
})

test('a pane the computer has no flow for keeps the conversation without the switch', async () => {
  const session = fixture.state.sessions[0]!
  const detail = { protocol: 1, revision: session.revision, session, entries: [{ id: 'e1', kind: 'assistant', text: 'bubble text', timestamp: session.updatedAt }], permissions: [], queued: [] }
  const { Failure } = await import('../src/protocol')
  const { user } = await openDesk(
    (_, __, path) => {
      if (path === '/m1/state') return fixture.state
      if (path === '/m1/sessions/s1') return detail
      if (path === '/m1/sessions/s1/mighty') throw new Failure('gone', 404)
      throw new Error('unexpected read ' + path)
    },
    fixture.info.access,
    [...fixture.info.capabilities, 'flow'],
  )
  await user.click(screen.getByText(session.title))
  expect(await screen.findByText('bubble text')).toBeTruthy()
  expect(screen.queryByRole('group', { name: w('viewSwitch') })).toBeNull()
  expect(screen.getByRole('textbox', { name: deskWords('composer.input.name') })).toBeTruthy()
})

test('an older computer keeps the conversation and is never asked for the flow', async () => {
  const session = fixture.state.sessions[0]!
  const reads: string[] = []
  const { user } = await openDesk((_, __, path) => {
    reads.push(path)
    if (path === '/m1/state') return fixture.state
    return { protocol: 1, revision: session.revision, session, entries: [], permissions: [], queued: [] }
  })
  await user.click(screen.getByText(session.title))
  await screen.findByRole('textbox')
  expect(screen.queryByRole('group', { name: w('viewSwitch') })).toBeNull()
  expect(reads.some((path) => path.endsWith('/mighty'))).toBe(false)
})

test("the host's sample reply parses and draws its blocks", async () => {
  const sample = (await import('../../native/contracts/fixtures/web-flow.json')).default
  const reply = flow.parse(JSON.parse(JSON.stringify(sample)))
  expect(reply.session.id).toBe(sample.session.id)
  const titled = Object.values(sample.mighty.blocks as Record<string, { title: string }>)
    .map((block) => block.title)
    .filter(Boolean)
  expect(titled.length).toBeGreaterThan(0)
  render(<FlowView paneId={sample.session.id} reply={reply} language="en" />)
  await screen.findByTestId('mighty-diagram', {}, { timeout: 15000 })
  for (const title of titled) expect((await screen.findAllByText(title)).length).toBeGreaterThan(0)
})

test('loading older requests stays a no-op in the browser', async () => {
  const host = new FlowHost('pane-1', translate({}))
  const reply = parsed()
  reply.mighty = { ...reply.mighty, inputs: { ...reply.mighty.inputs!, history: { text: 'older', acts: false, phase: 'window' } } }
  host.show(reply)
  const before = host.store.getState()
  await expect(host.bridge.call('mightyLoadOlder', { paneId: 'pane-1' })).resolves.toBeNull()
  expect(host.store.getState()).toBe(before)
})

test('the result files of a run open and close in this tab, as the host would', async () => {
  const host = new FlowHost('pane-1', translate({}))
  host.show(parsed())
  const open = () => host.store.getState().mighty['pane-1']?.inputs?.resultFilesRunID
  expect(open()).toBeUndefined()
  await host.bridge.call('mightyResultFiles', { paneId: 'pane-1', runId: 'run-1' })
  expect(open()).toBe('run-1')
  // A new reply keeps it open; a run with no files changes nothing.
  host.show(parsed())
  await host.bridge.call('mightyResultFiles', { paneId: 'pane-1', runId: 'run-none' })
  expect(open()).toBe('run-1')
  await host.bridge.call('mightyResultFiles', { paneId: 'pane-1', runId: 'run-1' })
  expect(open()).toBeUndefined()
  await host.bridge.call('mightyResultFiles', { paneId: 'pane-1', runId: 'run-1' })
  await host.bridge.call('mightyResultFiles', { paneId: 'pane-1' })
  expect(open()).toBeUndefined()
})

test('bidi controls are written out in every text and key of a reply, and an untouched reply is kept as it is', () => {
  const plain = { a: ['x', { b: 'y' }] }
  expect(visible(plain)).toBe(plain)
  const shown = visible({ ['id\u202e']: { title: 'report\u202etxt.exe', list: ['ok', '\u2066x'] } })
  expect(shown).toEqual({ 'id\\u202E': { title: 'report\\u202Etxt.exe', list: ['ok', '\\u2066x'] } })
})

test("a dialog's size is kept in this tab only, never in the browser's storage", () => {
  const before = localStorage.length
  expect(loadSize('turnAudit')).toBeNull()
  saveSize('turnAudit', { width: 640.4, height: 480.6 })
  expect(loadSize('turnAudit')).toEqual({ width: 640, height: 481 })
  expect(localStorage.length).toBe(before)
})
