// @vitest-environment jsdom
// MC-546: a computer shown without a link: what was stored or last read first, then what it sends, and nothing that acts in between.
import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeAll, expect, test, vi } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { stillLoop } from '../src/away'
import { FLOW_EVERY } from '../src/Conversation'
import { content, sidebar } from '../src/Dashboard'
import { Desk, type Away } from '../src/desk'
import { t, w } from '../src/i18n'
import type { Loop } from '../src/loopData'
import { Failure, type Computer, type ConnectionEvents, type Pipe, type Problem } from '../src/protocol'
import { Shelf } from '../src/shelf'
import { Shell } from '../src/Shell'
import type { Records } from '../src/stored'
import { flowReply } from './flowFixture'
import { roomForDiagram } from './flowSetup'
import { deskWords, mac, machines, pc, primary } from './render'

beforeAll(() => roomForDiagram())
afterEach(() => {
  cleanup()
  vi.useRealTimers()
})

const [first] = fixture.state.sessions
const entry = (id: string, text: string) => ({ id, kind: 'assistant', text, timestamp: '2026-12-16T06:00:00Z' })
const detail = (text: string, more: object = {}) => ({
  protocol: 1, revision: 1, session: first, entries: [entry('e1', text)], permissions: [], queued: [], ...more,
})
const named = (title: string, revision = 4) => ({ ...fixture.state, revision, sessions: [{ ...first!, title }, ...fixture.state.sessions.slice(1)] })
const quietBots = { timeZone: 'UTC', paused: false, approvals: [], reports: [], bots: [] }
type Replies = Record<string, unknown>
const at = Date.parse('2026-12-20T03:00:00Z')

/** The store of every computer, by server and path; `wait` holds its answers. */
function store(kept: Record<string, Replies> = {}) {
  const box = {
    wait: undefined as Promise<void> | undefined,
    dropped: [] as string[],
    has: (host: Computer, path: string) => kept[host.serverId]?.[path],
  }
  const records = {
    async get(host: Computer, path: string) {
      const data = kept[host.serverId]?.[path]
      await box.wait
      return data === undefined ? undefined : { at, data: structuredClone(data) }
    },
    async put(host: Computer, path: string, data: unknown, _at: number, alive: () => boolean) {
      if (alive()) (kept[host.serverId] ??= {})[path] = data
    },
    async remove(host: Computer, path: string) {
      delete kept[host.serverId]?.[path]
    },
    async drop(host: Computer) {
      box.dropped.push(host.serverId)
      delete kept[host.serverId]
    },
    prune: vi.fn(async () => {}),
  } as unknown as Records & { prune: ReturnType<typeof vi.fn> }
  return Object.assign(box, { records, shelf: (host: Computer) => new Shelf(Promise.resolve(records), host) })
}
const base = (title = 'Stored title', more: Replies = {}): Replies => ({ '/m1/info': fixture.info, '/m1/state': named(title), ...more })

/** A computer whose links open when the test says so. */
function links(replies: (path: string, method: string, host: Computer) => unknown) {
  const made: { events: ConnectionEvents; open: () => void; fail: (problem: Problem) => void }[] = []
  const asked: string[] = []
  const connect = (host: Computer, events: ConnectionEvents) => {
    const link = Promise.withResolvers<Pipe>()
    made.push({
      events,
      open: () =>
        link.resolve({
          device: 'test-device',
          close() {},
          async request(method, path) {
            asked.push(method + ' ' + path)
            return replies(path, method, host)
          },
        }),
      fail: (problem) => link.reject(new Failure(problem)),
    })
    return link.promise
  }
  return { connect, made, asked }
}
const computer = (state: unknown, more: Replies = {}) => (path: string) => {
  const reply = { '/m1/info': fixture.info, '/m1/state': state, '/m1/bots': quietBots, '/m1/loops': { enabled: true, loops: [] }, ...more }[path]
  if (reply === undefined) throw new Failure('gone', 404)
  if (reply instanceof Failure) throw reply
  return reply
}
const show = (desk: Desk) => {
  render(<Shell desk={desk} computers={machines} start={null} content={content} sidebar={sidebar} />)
  return userEvent.setup()
}
const away = (desk: Desk) => {
  const view = desk.snapshot()
  if (view.kind !== 'stored') throw new Error('not away but ' + view.kind)
  return view as Away
}
const title = (text: string) => within(screen.getByTestId('sidebar')).findByText(text)

// ---- the desk ----
test('the stored state comes before the link, and the computer’s answer takes its place whatever its revision', async () => {
  const { connect, made } = links(computer(named('Live title', 1)))
  const { shelf } = store({ [mac.serverId]: base() })
  const desk = new Desk(connect, shelf)
  const selected = desk.select(mac)
  // The link is asked for at once, not after the store.
  expect(made).toHaveLength(1)
  await vi.waitFor(() => expect(desk.snapshot().kind).toBe('stored'))
  expect(away(desk)).toMatchObject({ at, link: { kind: 'loading' }, data: { revision: 4, sessions: [{ title: 'Stored title' }, {}, {}] } })
  const { visit } = away(desk)
  made[0]!.events.pending(true)
  expect(away(desk).link).toEqual({ kind: 'pending', phone: true })
  made[0]!.open()
  await selected
  expect(desk.snapshot()).toMatchObject({ kind: 'online', visit, data: { revision: 1, sessions: [{ title: 'Live title' }, {}, {}] } })
})

test('a store that answers late neither covers the live data nor shows a computer no longer chosen', async () => {
  const { connect, made } = links((path, _, host) => computer(named(host.platform + ' live', 1))(path))
  const box = store({ [mac.serverId]: base('mac stored'), [pc.serverId]: base('pc stored') })
  const slow = Promise.withResolvers<void>()
  box.wait = slow.promise
  const desk = new Desk(connect, box.shelf)
  const seen: string[] = []
  desk.subscribe(() => {
    const view = desk.snapshot()
    if (view.kind === 'stored') seen.push(view.host.platform + ': ' + view.data.sessions[0]!.title)
  })
  const online = desk.select(mac)
  made[0]!.open()
  await online
  slow.resolve()
  await box.records.get(mac, '/m1/state')
  await new Promise((done) => setImmediate(done))
  expect(desk.snapshot()).toMatchObject({ kind: 'online', data: { sessions: [{ title: 'darwin live' }, {}, {}] } })
  expect(seen).toEqual([])

  // A → B → A: the first A and the B answer while the last A still waits for its own.
  desk.disconnect()
  const turn = () => new Promise((done) => setImmediate(done))
  const holds: (() => void)[] = []
  for (const [host, title] of [[mac, 'first'], [pc, 'other'], [mac, 'last']] as const) {
    await box.records.put(host, '/m1/state', named(title), at, () => true)
    const held = Promise.withResolvers<void>()
    holds.push(held.resolve)
    box.wait = held.promise
    void desk.select(host)
    await turn()
  }
  for (const answer of holds.slice(0, 2)) {
    answer()
    await turn()
    expect(desk.snapshot()).toMatchObject({ kind: 'loading', host: { serverId: mac.serverId } })
  }
  holds[2]!()
  await vi.waitFor(() => expect(desk.snapshot().kind).toBe('stored'))
  expect(seen).toEqual(['darwin: last'])
})

test('without a link no command is sent, whatever the stored rights say', async () => {
  const { connect, made, asked } = links(computer(fixture.state))
  const { shelf } = store({ [mac.serverId]: base() })
  const desk = new Desk(connect, shelf)
  const selected = desk.select(mac)
  await vi.waitFor(() => expect(desk.snapshot().kind).toBe('stored'))
  const before = away(desk)
  expect(fixture.info.access).toMatchObject({ execute: true, respond: true })
  expect(before.info.access).toEqual({ read: true, execute: false, respond: false, settings: false })
  const forged = { ...before, info: { ...before.info, access: { read: true as const, execute: true, respond: true, settings: true } } }
  const refused = async (view: Away) => {
    for (const permission of ['execute', 'respond'] as const)
      await expect(desk.command(view, '/m1/sessions/s1/submit', { text: 'x' }, permission)).rejects.toMatchObject({ reason: 'offline' })
  }
  await refused(before)
  await refused(forged)
  expect(asked).toEqual([])
  made[0]!.open()
  await selected
  // Nor with a view from before the link.
  desk.disconnect()
  await refused(forged)
  expect(asked.filter((call) => call.startsWith('POST'))).toEqual([])
})

test.each(['offline', 'timeout', 'slow', 'busy', 'authOffline'] as const)('a link that ends as %s keeps the stored screens and the store', async (problem) => {
  const { connect, made } = links(computer(fixture.state))
  const box = store({ [mac.serverId]: base() })
  const desk = new Desk(connect, box.shelf)
  // Failed before the store answered, and after.
  for (const early of [true, false]) {
    const slow = Promise.withResolvers<void>()
    box.wait = early ? slow.promise : undefined
    const selected = desk.select(mac)
    if (!early) await vi.waitFor(() => expect(desk.snapshot().kind).toBe('stored'))
    made.at(-1)!.fail(problem)
    await selected
    if (early) expect(desk.snapshot()).toMatchObject({ kind: 'error', problem })
    slow.resolve()
    await vi.waitFor(() => expect(away(desk).link).toMatchObject({ kind: 'error', problem, stage: 'account', reconnect: false }))
    desk.disconnect()
  }
  expect(box.dropped).toEqual([])
  expect(box.has(mac, '/m1/state')).toBeTruthy()
})

test.each(['revoked', 'denied', 'keyChanged'] as const)('a computer that answers %s takes its data off the screen and out of the store', async (problem) => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const { connect, made } = links(computer(named('Live title')))
  const box = store({ [mac.serverId]: base(), [pc.serverId]: base() })
  const desk = new Desk(connect, box.shelf)
  // Refused while connecting.
  const slow = Promise.withResolvers<void>()
  box.wait = slow.promise
  const refused = desk.select(mac)
  made[0]!.fail(problem)
  await refused
  slow.resolve()
  await vi.advanceTimersByTimeAsync(10)
  expect(desk.snapshot()).toMatchObject({ kind: 'error', problem })
  expect(desk.snapshot()).not.toHaveProperty('data')
  expect(box.dropped).toEqual([mac.serverId])
  expect(box.has(pc, '/m1/state')).toBeTruthy()

  // Refused once online, with a write still waiting.
  const selected = desk.select(mac)
  made[1]!.open()
  await selected
  made[1]!.events.closed(new Failure(problem))
  expect(desk.snapshot()).toMatchObject({ kind: 'error', problem })
  await vi.advanceTimersByTimeAsync(60_000)
  expect(box.has(mac, '/m1/state')).toBeUndefined()
})

test('what is read is stored, and a pane that closed meanwhile is dropped with the next connection', async () => {
  const { connect, made } = links(computer(named('Live title')))
  const box = store()
  const desk = new Desk(connect, box.shelf)
  const selected = desk.select(mac)
  made[0]!.open()
  await selected
  desk.disconnect()
  await vi.waitFor(() => expect(box.has(mac, '/m1/state')).toMatchObject({ sessions: [{ title: 'Live title' }, {}, {}] }))
  expect(box.records.prune).toHaveBeenCalledWith(mac, new Set(['s1', 's2', 's3']), fixture.info.capabilities)
})

test('with a store that fails, or none, the page is as before', async () => {
  const broken = { get: async () => Promise.reject(new Error('blocked')), put: async () => Promise.reject(new Error('blocked')) } as unknown as Records
  for (const shelf of [
    () => new Shelf(Promise.resolve(broken), mac),
    () => new Shelf(new Promise<undefined>(() => {}), mac),
    () => new Shelf(Promise.resolve(undefined), mac),
    () => undefined,
  ]) {
    const { connect, made } = links(computer(named('Live title')))
    const desk = new Desk(connect, shelf)
    const failing = desk.select(mac)
    expect(desk.snapshot().kind).toBe('loading')
    made[0]!.fail('offline')
    await failing
    expect(desk.snapshot()).toMatchObject({ kind: 'error', problem: 'offline', reconnect: false })
    const selected = desk.select(mac)
    made[1]!.open()
    await selected
    expect(desk.snapshot()).toMatchObject({ kind: 'online', data: { sessions: [{ title: 'Live title' }, {}, {}] } })
    desk.disconnect()
  }
})

// ---- the screens ----
const kept = (more: Replies = {}) => ({ [mac.serverId]: base('Stored title', { '/m1/sessions/s1': detail('Stored words'), '/m1/bots': quietBots, '/m1/loops': { enabled: true, loops: [] }, ...more }) })

test('the stored screens open at once, say so, and turn into the live ones in place', async () => {
  const live = Promise.withResolvers<void>()
  const { connect, made } = links(async (path) => {
    if (path === '/m1/sessions/s1') await live.promise
    return computer(named('Live title', 1), { '/m1/sessions/s1': detail('Live words') })(path)
  })
  const desk = new Desk(connect, store(kept()).shelf)
  const user = show(desk)
  const selected = act(() => void desk.select(mac))
  await user.click(await screen.findByText('Stored title'))
  const words = await screen.findByText('Stored words')
  const notice = screen.getByTestId('away')
  expect(within(notice).getByRole('status').textContent).toContain(t('web.client.lastData', { time: '' }).split('·')[0]!.trim())
  expect(within(notice).queryByRole('button')).toBeNull()
  const box = await screen.findByRole<HTMLTextAreaElement>('textbox')
  await user.type(box, 'my draft')
  expect(primary().disabled).toBe(true)
  await user.keyboard('{Enter}')

  const list = words.closest('.transcript')!
  await selected
  await act(async () => made[0]!.open())
  await title('Live title')
  // The older words stay until the pane's own reply is here; then they give way, in the same place.
  expect(screen.queryByTestId('away')).toBeNull()
  expect(screen.getByText('Stored words')).toBeTruthy()
  await act(async () => live.resolve())
  await screen.findByText('Live words')
  expect(screen.queryByText('Stored words')).toBeNull()
  expect(document.contains(list)).toBe(true)
  expect(screen.getByRole('textbox')).toBe(box)
  expect(document.activeElement).toBe(box)
  expect(box.value).toBe('my draft')
  await waitFor(() => expect(primary().disabled).toBe(false))
})

test('a link that drops leaves the screen, its words and its scroll, and a reconnect goes on from there', async () => {
  let words = 'First words'
  const { connect, made, asked } = links((path) => computer(named('Live title'), { '/m1/sessions/s1': detail(words) })(path))
  // No store at all: what the tab has is enough, also for a one-time computer.
  const desk = new Desk(connect)
  const user = show(desk)
  act(() => void desk.select(mac))
  await act(async () => made[0]!.open())
  await user.click(await title('Live title'))
  const box = await screen.findByRole<HTMLTextAreaElement>('textbox')
  await user.type(box, 'half')
  const list = screen.getByText('First words').closest('.transcript')!
  await act(async () => window.dispatchEvent(new Event('offline')))
  const notice = screen.getByTestId('away')
  expect(notice.textContent).toContain(w('offline'))
  expect(screen.getByText('First words').closest('.transcript')).toBe(list)
  expect(primary().disabled).toBe(true)
  expect(document.querySelector('.top .status')!.textContent).toBe(w('disconnected'))
  const calls = asked.length

  // The browser is back online: it connects by itself, as before.
  words = 'Later words'
  await act(async () => window.dispatchEvent(new Event('online')))
  expect(made).toHaveLength(2)
  expect(asked).toHaveLength(calls)
  await act(async () => made[1]!.open())
  await screen.findByText('Later words')
  expect(document.contains(list)).toBe(true)
  expect(screen.getByRole('textbox')).toBe(box)
  expect(box.value).toBe('half')
  expect(screen.queryByTestId('away')).toBeNull()
})

test.each(['chat', 'flow'])('%s hides old decisions until the new link returns the pane details', async (mode) => {
  const permission = { id: 'p', runId: 's1', toolName: 'Bash', title: 'Previous request', summary: '', fields: [], canAllow: true }
  const session = { ...first!, pendingPermissions: 1, pendingQuestions: 0 }
  const state = { ...fixture.state, sessions: [session] }
  const fresh = Promise.withResolvers<unknown>()
  const info = mode === 'flow' ? { ...fixture.info, capabilities: [...fixture.info.capabilities, 'flow'] } : fixture.info
  const { connect, made, asked } = links((path) => computer(state, {
    '/m1/info': info,
    '/m1/sessions/s1': made.length === 1 ? detail('Words', { session, permissions: [permission] }) : fresh.promise,
    '/m1/sessions/s1/mighty': { ...flowReply, session: { ...flowReply.session, id: session.id } },
  })(path))
  const desk = new Desk(connect)
  desk.routes.set(mac.serverId, { section: 'workspaces', sessionId: session.id })
  show(desk)
  act(() => void desk.select(mac))
  await act(async () => made[0]!.open())
  if (mode === 'flow') await screen.findByTestId('mighty-diagram')
  else await screen.findByText('Words')
  const panel = within(document.querySelector<HTMLElement>('.conversation')!)
  await panel.findByText(w('viewRequest'))
  const inactive = () => {
    expect(panel.queryByText(w('viewRequest'))).toBeNull()
    expect(panel.queryByText('Previous request')).toBeNull()
    expect(panel.queryByText(w('waiting') + ' · 1')).toBeNull()
    expect(panel.queryByText(w('asking') + ' · 1')).toBeNull()
    expect(panel.getByText(t('myWork.checking'))).toBeTruthy()
  }
  await act(async () => window.dispatchEvent(new Event('offline')))
  inactive()
  await act(async () => window.dispatchEvent(new Event('online')))
  await act(async () => made[1]!.open())
  await waitFor(() => expect(asked.filter((call) => call === 'GET /m1/sessions/s1')).toHaveLength(2))
  inactive()
  await act(async () => fresh.resolve(detail('Later', { session, permissions: [{ ...permission, id: 'new', title: 'New request' }] })))
  await panel.findByText('New request')
  expect(panel.getByText(w('viewRequest'))).toBeTruthy()
  expect(asked.some((call) => call.startsWith('POST'))).toBe(false)
})

test('a request whose answer was lost with the link is told, and its form stays locked', async () => {
  const reply = Promise.withResolvers<unknown>()
  const { connect, made } = links((path, method) => (method === 'POST' ? reply.promise : computer(named('Live title'), { '/m1/sessions/s1': detail('Words') })(path)))
  const desk = new Desk(connect, store().shelf)
  const user = show(desk)
  act(() => void desk.select(mac))
  await act(async () => made[0]!.open())
  await user.click(await title('Live title'))
  await user.type(await screen.findByRole('textbox'), 'only once')
  await user.click(primary())
  await act(async () => {
    made[0]!.events.closed(new Failure('offline'))
    reply.reject(new Failure('offline'))
  })
  const lost = () => within(screen.getByTestId('away')).getByRole('alert').textContent
  expect(lost()).toBe(w('unknown'))
  expect(screen.getByRole('textbox')).toHaveProperty('readOnly', true)
  // The warning outlives a reconnect that fails.
  await user.click(within(screen.getByTestId('away')).getByText(w('reconnect')))
  expect(lost()).toBe(w('unknown'))
  await act(async () => made[1]!.fail('offline'))
  expect(lost()).toBe(w('unknown'))
  expect(screen.getByRole('textbox')).toHaveProperty('readOnly', true)
})

test('a request being answered stays with its controls off, and the inbox claims nothing about others', async () => {
  const asking = { ...named('Live title'), sessions: [{ ...first!, pendingPermissions: 1, pendingQuestions: 0 }] }
  const permission = { id: 'p', runId: 'r', toolName: 'Bash', title: 'Run a command', summary: 'rm notes.txt', fields: [], canAllow: true }
  const current = detail('Words', { session: asking.sessions[0], permissions: [permission] })
  const fresh = Promise.withResolvers<unknown>()
  const { connect, made, asked } = links((path) => computer(asking, {
    '/m1/sessions/s1': made.length === 1 ? current : fresh.promise,
  })(path))
  const desk = new Desk(connect, store().shelf)
  desk.routes.set(mac.serverId, { section: 'inbox', sessionId: 's1' })
  const user = show(desk)
  act(() => void desk.select(mac))
  await act(async () => made[0]!.open())
  const allow = await screen.findByText<HTMLButtonElement>(t('permission.allowOnce'))
  await waitFor(() => expect(allow.disabled).toBe(false))
  const inbox = await screen.findByTestId('sidebar-inbox')
  expect(inbox.querySelector('.sidebar-review-count')?.textContent).toBe('1')
  expect(document.querySelector('.side .sidebar-pane-wait')).toBeTruthy()
  await act(async () => window.dispatchEvent(new Event('offline')))
  expect(allow.isConnected && allow.disabled).toBe(true)
  await user.click(allow)
  expect(document.querySelector('.sidebar-review-count')).toBeNull()
  expect(document.querySelector('.side .sidebar-pane-wait')).toBeNull()
  const listing = within(document.querySelector<HTMLElement>('.listing')!)
  expect(listing.getByText(t('web.client.awayInbox'))).toBeTruthy()
  expect(listing.getByText(t('myWork.checking'))).toBeTruthy()
  expect(listing.queryByText(t('myWork.empty'))).toBeNull()
  expect(listing.queryByText(t('myWork.summary', { windows: '1', requests: '1' }))).toBeNull()
  expect(listing.queryByText(first!.title)).toBeNull()
  expect(inbox.getAttribute('aria-description')).toBe(t('myWork.checking'))
  await act(async () => window.dispatchEvent(new Event('online')))
  await act(async () => made[1]!.open())
  await waitFor(() => expect(asked.filter((call) => call === 'GET /m1/sessions/s1')).toHaveLength(2))
  expect(allow.isConnected && allow.disabled).toBe(true)
  await user.click(allow)
  await act(async () => fresh.resolve(current))
  await waitFor(() => expect(allow.isConnected && !allow.disabled).toBe(true))
  expect(asked.some((call) => call.startsWith('POST'))).toBe(false)
})

test('a screen that is not stored says so once the link has failed', async () => {
  const { connect, made } = links(computer(fixture.state))
  const desk = new Desk(connect, store({ [mac.serverId]: base() }).shelf)
  const user = show(desk)
  act(() => void desk.select(mac))
  await user.click(await screen.findByText('Stored title'))
  expect(screen.queryByText(t('web.client.notStored'))).toBeNull()
  await act(async () => made[0]!.fail('offline'))
  expect((await screen.findAllByText(t('web.client.notStored'))).length).toBeGreaterThan(0)
  expect(screen.queryByRole('textbox')).toBeNull()
})

test('a stored flow opens without a link, and no clock runs on in it', async () => {
  const flow = { ...structuredClone(flowReply), session: { ...flowReply.session, id: 's1' } }
  const { connect } = links(computer(fixture.state))
  const info = { ...fixture.info, capabilities: ['bots', 'loops', 'flow'] }
  const box = store(kept({ '/m1/info': info, '/m1/sessions/s1/mighty': flow }))
  const desk = new Desk(connect, box.shelf)
  const user = show(desk)
  act(() => void desk.select(mac))
  await user.click(await screen.findByText('Stored title'))
  const diagram = await screen.findByTestId('desk-flow')
  await within(diagram).findAllByText('Write the toggle')
  const words = diagram.textContent
  // Its cards ran when the computer last answered; how long since then is not known.
  expect(words).not.toMatch(/\d+\s?(h|m|s|시간|분|초)\b.*\d+\s?(m|s|분|초)\b.*npm run build/)
  vi.useFakeTimers({ toFake: ['setInterval', 'setTimeout', 'Date'], now: Date.now() })
  await act(() => vi.advanceTimersByTimeAsync(FLOW_EVERY + 5000))
  expect(diagram.textContent).toBe(words)
})

test('a loop that ran shows the time it had run when the computer last answered', () => {
  const started = { state: 'running', startedAt: '2026-12-20T02:20:00Z', progress: { since: '2026-12-20T02:50:00Z' } } as Loop
  expect(stillLoop(started, at)).toMatchObject({ activeMinutes: 40, activeAt: undefined, progress: { since: '' } })
  expect(stillLoop({ ...started, activeMinutes: 5, activeAt: '2026-12-20T02:50:00Z' }, at)).toMatchObject({ activeMinutes: 15, activeAt: undefined })
  // Paused: its time stands already.
  const paused = { ...started, state: 'paused' } as Loop
  expect(stillLoop(paused, at)).toBe(paused)
})

test('a goal being written for a new loop outlives a lost link', async () => {
  const { connect, made } = links(computer(fixture.state))
  const desk = new Desk(connect, store().shelf)
  desk.routes.set(mac.serverId, { section: 'loops', create: true, seed: {} })
  const user = show(desk)
  act(() => void desk.select(mac))
  await act(async () => made[0]!.open())
  const goal = await screen.findByLabelText<HTMLTextAreaElement>(deskWords('loop.ui.create.goal'))
  await user.type(goal, 'Make it pass')
  const draft = screen.getByText<HTMLButtonElement>(w('draft'))
  expect(draft.disabled).toBe(false)
  await act(async () => window.dispatchEvent(new Event('offline')))
  expect(goal.isConnected && goal.value).toBe('Make it pass')
  expect(draft.disabled).toBe(true)
  await act(async () => window.dispatchEvent(new Event('online')))
  await act(async () => made[1]!.open())
  await waitFor(() => expect(draft.disabled).toBe(false))
  expect(goal.value).toBe('Make it pass')
})

// ---- what a person was answering as the link went (MC-548) ----
/** Two links: a command on the first one never gets its answer, the second one takes it. */
function twice(state: unknown, more: Replies) {
  const lost = Promise.withResolvers<never>()
  lost.promise.catch(() => {})
  const posts: string[] = []
  const { connect, made } = links((path, method) => {
    if (method !== 'POST') return computer(state, more)(path)
    posts.push(made.length + ' ' + path)
    return made.length === 1 ? lost.promise : { ok: true, ...(more['POST ' + path] as object) }
  })
  const again = async () => {
    await act(async () => {
      made[0]!.events.closed(new Failure('offline'))
      lost.reject(new Failure('offline'))
    })
    await act(async () => window.dispatchEvent(new Event('online')))
    await act(async () => made[1]!.open())
  }
  return { desk: new Desk(connect, store().shelf), made, posts, again }
}

test('a request whose answer the computer never got can be answered on the next link, and only there', async () => {
  const perm = { id: 'p', runId: 'r', toolName: 'Bash', title: 'Run a command', summary: 'rm notes.txt', fields: [], canAllow: true }
  const asking = { ...fixture.state, sessions: [{ ...first!, pendingPermissions: 1, pendingQuestions: 0 }] }
  const { desk, made, posts, again } = twice(asking, { '/m1/sessions/s1': detail('words', { session: asking.sessions[0], permissions: [perm] }) })
  desk.routes.set(mac.serverId, { section: 'inbox', sessionId: 's1' })
  const user = show(desk)
  act(() => void desk.select(mac))
  await act(async () => made[0]!.open())
  const allow = await screen.findByText<HTMLButtonElement>(t('permission.allowOnce'))
  await waitFor(() => expect(allow.disabled).toBe(false))
  await user.click(allow)
  expect(allow.disabled).toBe(true)
  await again()
  await waitFor(() => expect(allow.disabled).toBe(false))
  await user.click(allow)
  expect(posts).toEqual(['1 /m1/sessions/s1/permission', '2 /m1/sessions/s1/permission'])
  // Taken: it stays locked while the list still shows it.
  await waitFor(() => expect(screen.getByText(w('sentAnswer'))).toBeTruthy())
  expect(allow.disabled).toBe(true)
})

test('a bot’s run the computer never heard about can be approved on the next link', async () => {
  const approval = { id: 'a1', handle: 'dev', paneId: 's1', rule: 'Issues', type: 'issue', subject: '#1', what: 'Start a run', at: '2026-12-16T06:00:00Z' }
  const { desk, made, posts, again } = twice(fixture.state, { '/m1/bots': { ...quietBots, approvals: [approval] } })
  desk.routes.set(mac.serverId, { section: 'inbox', approvalId: 'a1' })
  const user = show(desk)
  act(() => void desk.select(mac))
  await act(async () => made[0]!.open())
  const approve = await waitFor(() => screen.getAllByText<HTMLButtonElement>(w('approveRun')).find((item) => item.closest('article'))!)
  await waitFor(() => expect(approve.disabled).toBe(false))
  await user.click(approve)
  await again()
  await waitFor(() => expect(approve.disabled).toBe(false))
  await user.click(approve)
  expect(posts).toEqual(['1 /m1/bot-approvals/a1/approve', '2 /m1/bot-approvals/a1/approve'])
})

test('a confirmation left open over a reconnect acts on the link there is', async () => {
  const running = {
    ...{ id: 'loop', workspaceId: 'w1', goal: 'g', criteria: [], limits: { maxIterations: 5, maxMinutes: 5, maxCostUsd: 1 } },
    ...{ paneId: 's1', title: 'Sync', state: 'running', phase: 'verify', costUsd: 0.3, iterations: [], startedAt: '2026-12-16T06:00:00Z' },
  }
  const { desk, made, posts, again } = twice(fixture.state, {
    ...{ '/m1/loops': { enabled: true, loops: [running] }, '/m1/loops/loop/rounds': { rounds: {} } },
    'POST /m1/loops/loop/stop': { ...running, state: 'stopped' },
  })
  desk.routes.set(mac.serverId, { section: 'loops', id: 'loop' })
  const user = show(desk)
  act(() => void desk.select(mac))
  await act(async () => made[0]!.open())
  const stop = await screen.findByTestId<HTMLButtonElement>('loop-stop', undefined, { timeout: 8000 })
  await waitFor(() => expect(stop.matches(':disabled')).toBe(false))
  await user.click(stop)
  await screen.findByTestId('desk-ask')
  await again()
  const yes = screen.getByText<HTMLButtonElement>(w('confirm'))
  await waitFor(() => expect(yes.disabled).toBe(false))
  await user.click(yes)
  await waitFor(() => expect(posts).toEqual(['2 /m1/loops/loop/stop']))
  expect(screen.queryByText(w('offline'))).toBeNull()
})
