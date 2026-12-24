// @vitest-environment jsdom
// MC-514 (from the MC-511 perf review): how many reads an open conversation costs while its pane keeps moving, and that a hidden
// tab and a busy computer cost nothing and never end the link.
import { afterEach, beforeAll, beforeEach, expect, test, vi } from 'vitest'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { Desk } from '../src/desk'
import { Shell } from '../src/Shell'
import { content, sidebar } from '../src/Dashboard'
import { FLOW_EVERY } from '../src/Conversation'
import { computer, Failure, type ConnectionEvents } from '../src/protocol'
import { flowReply } from './flowFixture'
import { roomForDiagram } from './flowSetup'

// The screens' own files are loaded first: how long that takes is the machine's, and no test's time.
beforeAll(async () => {
  roomForDiagram()
  await Promise.all([
    import('../src/DeskSidebar'),
    import('../src/deskWords').then((words) => words.loadDeskWords()),
    import('../src/Flow'),
  ])
}, 60_000)
// The tests' time is their own: a slow machine changes neither what they count nor how long they take.
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] })
})
const desks: Desk[] = []
afterEach(() => {
  // Also after a test that failed or ran out of time, so the next one starts clean.
  for (const desk of desks.splice(0)) desk.disconnect()
  cleanup()
  hide(false)
  vi.useRealTimers()
})

const mac = computer.parse(fixture.computers[0])
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms))
const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms))
/** Lets the page work until `done`: a lazy screen needs turns of the real event loop, whose number is not fixed. */
async function until(done: () => boolean) {
  for (let turn = 0; !done(); turn++) {
    if (turn > 2000) throw new Error('the page never got there')
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1)
      await new Promise((next) => setImmediate(next))
    })
  }
}
const flowPath = '/m1/sessions/s1/mighty'

let hidden = false
function hide(value: boolean) {
  hidden = value
  document.dispatchEvent(new Event('visibilitychange'))
}
Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => (hidden ? 'hidden' : 'visible') })

function stateWith(revision: number, paneRevision: number) {
  const state = structuredClone(fixture.state)
  state.revision = revision
  state.sessions[0]!.revision = paneRevision
  return state
}

// A computer that, like the host, refuses a ninth request in flight; every path answers after `latency(path)` ms.
function computerWith(latency: (path: string) => number = () => 0) {
  let state = stateWith(4, 1)
  const log: string[] = []
  const told: boolean[] = []
  const load = { pending: 0, most: 0, refused: 0 }
  const box: { events?: ConnectionEvents } = {}
  const reply = (path: string) => {
    if (path === '/m1/bots') return { timeZone: 'UTC', paused: false, approvals: [], reports: [], bots: [] }
    if (path === '/m1/loops') return { enabled: true, loops: [] }
    if (path === '/m1/info') return { ...fixture.info, capabilities: ['bots', 'loops', 'loopControl', 'flow'] }
    if (path === '/m1/state') return state
    const pane = state.sessions[0]!
    if (path === '/m1/sessions/s1')
      return { protocol: 1, revision: pane.revision, session: pane, entries: [], permissions: [], queued: [] }
    if (path === flowPath) return { ...structuredClone(flowReply), session: { ...flowReply.session, id: 's1' } }
    throw new Failure('gone', 404)
  }
  const desk = new Desk(async (_host, events) => {
    box.events = events
    return {
      device: 'dev',
      close() {},
      hidden: (value) => told.push(value),
      async request(method, path) {
        if (load.pending >= 8) {
          load.refused++
          log.push('REFUSED ' + path)
          throw new Failure('busy', 429)
        }
        load.pending++
        load.most = Math.max(load.most, load.pending)
        log.push(path)
        try {
          const ms = latency(path)
          if (ms) await sleep(ms)
          return structuredClone(reply(path))
        } finally {
          load.pending--
        }
      },
    }
  })
  desks.push(desk)
  const push = (paneMoved = true) => {
    state = stateWith(state.revision + 1, state.sessions[0]!.revision + Number(paneMoved))
    box.events!.notify({ scope: 'state', revision: state.revision })
  }
  return { desk, log, load, told, push, revision: () => state.sessions[0]!.revision }
}

async function openConversation(desk: Desk, log: string[]) {
  void desk.select(mac)
  await until(() => desk.snapshot().kind === 'online')
  render(<Shell desk={desk} computers={[mac]} start={null} content={content} sidebar={sidebar} />)
  await until(() => !!screen.queryByText('Review'))
  fireEvent.click(screen.getByText('Review'))
  await until(() => log.includes(flowPath))
  await pass(50)
}

test('a pane that keeps moving reads its detail each push but its flow at most once every few seconds, the last revision at the end', async () => {
  const { desk, log, push } = computerWith()
  await openConversation(desk, log)
  // The sidebar's bots and loops tabs are read once, whatever the panes do (MC-524).
  expect(log.slice(2).sort()).toEqual(['/m1/bots', '/m1/loops', '/m1/sessions/s1', flowPath].sort())
  log.length = 0
  // Before MC-514 every push read the state, the detail and the whole flow again.
  act(() => push())
  await pass(50)
  expect(log).toEqual(['/m1/state', '/m1/sessions/s1'])
  for (let i = 0; i < 4; i++) {
    act(() => push())
    await pass(100)
  }
  expect(log.filter((path) => path === flowPath)).toEqual([])
  await pass(FLOW_EVERY)
  // One trailing read brings the last revision.
  expect(log.filter((path) => path === flowPath)).toEqual([flowPath])
  expect(log.filter((path) => path === '/m1/state')).toHaveLength(5)
})

test.each([
  [700, 150],
  [1500, 400],
])('a flow that answers in %i ms under a push every 100 ms never fills the computer nor ends the link', async (flowMs, detailMs) => {
  const { desk, log, load, push } = computerWith((path) => (path === flowPath ? flowMs : path === '/m1/sessions/s1' ? detailMs : 20))
  await openConversation(desk, log)
  await pass(50)
  load.most = 0
  for (let i = 0; i < 30; i++) {
    act(() => push())
    await pass(100)
  }
  await pass(flowMs + 100)
  // Before MC-514: 8 in flight, refused flow reads, and at 1500 ms a refused state read that disconnected the computer.
  expect(load.refused).toBe(0)
  expect(load.most).toBeLessThanOrEqual(3)
  expect(log.filter((path) => path === flowPath).length).toBeLessThanOrEqual(3)
  expect(desk.snapshot().kind).toBe('online')
})

test('a hidden tab reads nothing and tells the computer; showing it reads each thing once', async () => {
  const { desk, log, told, push } = computerWith()
  await openConversation(desk, log)
  expect(told).toEqual([false])
  log.length = 0
  act(() => hide(true))
  expect(told).toEqual([false, true])
  for (let i = 0; i < 5; i++) {
    act(() => push())
    await pass(20)
  }
  expect(log).toEqual([])
  act(() => hide(false))
  await pass(50)
  expect(told).toEqual([false, true, false])
  expect([...log].sort()).toEqual(['/m1/bots', '/m1/loops', '/m1/info', '/m1/sessions/s1', '/m1/state', flowPath].sort())
})

test('a state read the computer refuses as busy keeps the link and is read again shortly', async () => {
  let refuse = true
  const { desk, log, push } = computerWith()
  await act(() => desk.select(mac))
  const pipe = (desk as unknown as { pipe: { request: (m: string, p: string) => Promise<unknown> } }).pipe
  const request = pipe.request.bind(pipe)
  pipe.request = async (method, path) => {
    if (path === '/m1/state' && refuse) {
      refuse = false
      throw new Failure('busy', 429)
    }
    return request(method, path)
  }
  log.length = 0
  push(false)
  await vi.advanceTimersByTimeAsync(10)
  expect(desk.snapshot().kind).toBe('online')
  expect(log).toEqual([])
  await vi.advanceTimersByTimeAsync(2000)
  expect(log).toContain('/m1/state')
  const view = desk.snapshot()
  expect(view.kind === 'online' && view.data.revision).toBe(5)
})

test.each([500, 6010])('hiding during a busy retry for %i ms leaves just one refresh on return', async (duration) => {
  let busy = false
  const { desk, log, push } = computerWith((path) => {
    if (busy && path === '/m1/state') throw new Failure('busy', 429)
    return 0
  })
  await desk.select(mac)
  const unwatch = desk.watch()
  try {
    busy = true
    push()
    await vi.advanceTimersByTimeAsync(0)
    log.length = 0
    hide(true)
    await vi.advanceTimersByTimeAsync(duration)
    expect(log).toEqual([])
    busy = false
    hide(false)
    await vi.advanceTimersByTimeAsync(2500)
    expect(log).toEqual(['/m1/info', '/m1/state'])
    expect(desk.snapshot()).toMatchObject({ kind: 'online', refresh: 1, data: { revision: 5 } })
  } finally {
    unwatch()
  }
})
