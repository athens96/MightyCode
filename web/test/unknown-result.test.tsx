// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest'
import { act, cleanup, screen } from '@testing-library/react'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { t, w } from '../src/i18n'
import { Failure } from '../src/protocol'
import { deskWords, mac, openDesk, pc, primary } from './render'

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

const session = fixture.state.sessions[0]!
const detail = { protocol: 1, revision: session.revision, session, entries: [], permissions: [], queued: [] }
const locked = () => screen.queryByText(w('sendLocked', { check: w('checkAgain'), dismiss: w('dismiss') }))

// The first POST loses its reply. The receipt lookup answers only when the test says so.
function lostReply() {
  const posts: string[] = []
  const lookup = Promise.withResolvers<unknown>()
  const receive = (_: unknown, method: string, path: string, body: unknown) => {
    if (method === 'POST') {
      posts.push(path)
      z.object({ actionId: z.uuidv4() }).parse(body)
      if (posts.length === 1) throw new Failure('timeout')
      return path.endsWith('/sessions') ? { sessionId: 's2' } : { accepted: 'queued' }
    }
    if (path.startsWith('/m1/requests/')) return lookup.promise
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/sessions/s1') return detail
    if (path === '/m1/sessions/s2') return { ...detail, session: fixture.state.sessions[1] }
    throw new Error('unexpected request ' + path)
  }
  return { posts, lookup, receive }
}

test.each([
  ['accepted', ''],
  ['rejected', 'do it once'],
] as const)('Send stays locked with a status until a lost reply is %s', async (state, after) => {
  const { posts, lookup, receive } = lostReply()
  const { user } = await openDesk(receive)
  await user.click(screen.getByText(session.title))
  await user.type(await screen.findByRole('textbox'), 'do it once')
  await user.click(primary())
  await screen.findByText(w('sendLocked', { check: w('checkAgain'), dismiss: w('dismiss') }))
  const send = primary()
  expect(send.disabled).toBe(true)
  expect(screen.getByRole('textbox')).toHaveProperty('value', 'do it once')
  await user.click(send)
  expect(posts).toHaveLength(1)

  await act(async () => lookup.resolve({ state }))
  expect(locked()).toBeNull()
  expect(screen.getByRole('textbox')).toHaveProperty('value', after)
  expect(screen.getByRole('textbox')).toHaveProperty('readOnly', false)
  if (!after) await user.type(screen.getByRole('textbox'), 'next')
  expect(primary().disabled).toBe(false)
})

test('dismissing an unresolved receipt releases Send but keeps the draft', async () => {
  const { posts, receive } = lostReply()
  const { user } = await openDesk(receive)
  await user.click(screen.getByText(session.title))
  await user.type(await screen.findByRole('textbox'), 'maybe sent')
  await user.click(primary())
  await screen.findByText(w('sendLocked', { check: w('checkAgain'), dismiss: w('dismiss') }))
  await user.click(screen.getByText(w('dismiss')))
  expect(locked()).toBeNull()
  expect(screen.getByRole('textbox')).toHaveProperty('value', 'maybe sent')
  await user.click(primary())
  expect(posts).toHaveLength(2)
})

test('a new window whose reply was lost cannot be created twice until the receipt resolves', async () => {
  const { posts, lookup, receive } = lostReply()
  const { user } = await openDesk(receive)
  await user.click(screen.getByRole('button', { name: deskWords('workspace.addPaneAccessibility', { workspace: 'Atlas' }) }))
  const create = () =>
    screen
      .getAllByText(w('newWindow'))
      .map((e) => e.closest('button'))
      .find((b) => b?.closest('form'))!
  await user.click(create())
  await screen.findByText(w('sendLocked', { check: w('checkAgain'), dismiss: w('dismiss') }))
  expect(create().disabled).toBe(true)
  await user.click(create())
  expect(posts).toEqual(['/m1/workspaces/w1/sessions'])
  await act(async () => lookup.resolve({ state: 'rejected' }))
  expect(locked()).toBeNull()
  expect(create().disabled).toBe(false)
})

test('a disconnect keeps the typed draft and the open window for the same computer only', async () => {
  const { user, desk } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/sessions/s1') return detail
    throw new Error('unexpected request ' + path)
  })
  await user.click(screen.getByText(session.title))
  await user.type(await screen.findByRole('textbox'), 'half typed')
  await act(async () => window.dispatchEvent(new Event('offline')))
  // MC-546: the window stays with its words, and nothing can be sent.
  expect(screen.getByRole('textbox')).toHaveProperty('value', 'half typed')
  expect(primary().disabled).toBe(true)
  await user.click(screen.getByText(w('reconnect')))
  expect(await screen.findByRole('textbox')).toHaveProperty('value', 'half typed')

  await act(() => desk.select(pc))
  await user.click(await screen.findByText(session.title))
  expect(await screen.findByRole('textbox')).toHaveProperty('value', '')
  await act(() => desk.select(mac))
  expect(await screen.findByRole('textbox')).toHaveProperty('value', 'half typed')
})

test('a request cut off by a disconnect stays locked after reconnecting until its receipt is found', async () => {
  const reply = Promise.withResolvers<unknown>()
  const lookup = Promise.withResolvers<unknown>()
  const posts: unknown[] = []
  const { user } = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      posts.push(body)
      return reply.promise
    }
    if (path.startsWith('/m1/requests/')) return lookup.promise
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/sessions/s1') return detail
    throw new Error('unexpected request ' + path)
  })
  await user.click(screen.getByText(session.title))
  await user.type(await screen.findByRole('textbox'), 'sent while leaving')
  await user.click(primary())
  await act(async () => {
    window.dispatchEvent(new Event('offline'))
    reply.reject(new Failure('offline'))
  })
  await user.click(screen.getByText(w('reconnect')))
  expect(await screen.findByRole('textbox')).toHaveProperty('value', 'sent while leaving')
  expect(screen.getByRole('textbox')).toHaveProperty('readOnly', true)
  expect(locked()).toBeTruthy()
  await act(async () => lookup.resolve({ state: 'accepted', runId: 'run-1' }))
  expect(locked()).toBeNull()
  expect(screen.getByRole('textbox')).toHaveProperty('value', '')
  expect(posts).toHaveLength(1)
})

test('a lost reply does not hold back Stop once the pane runs', async () => {
  const { lookup, receive } = lostReply()
  let status = 'idle'
  const now = () => ({ ...session, status })
  const { user, desk } = await openDesk((view, method, path, body) => {
    if (method !== 'POST' && path === '/m1/state') return { ...fixture.state, sessions: [now(), ...fixture.state.sessions.slice(1)] }
    if (method !== 'POST' && path === '/m1/sessions/s1') return { ...detail, revision: detail.revision + (status === 'running' ? 1 : 0), session: now() }
    return receive(view, method, path, body)
  })
  await user.click(screen.getByText(session.title))
  await user.type(await screen.findByRole('textbox'), 'do it')
  await user.click(primary())
  await screen.findByText(w('sendLocked', { check: w('checkAgain'), dismiss: w('dismiss') }))
  await act(async () => lookup.resolve({ state: 'unknown' }))
  status = 'running'
  await act(() => desk.refresh())
  expect((await screen.findByRole<HTMLButtonElement>('button', { name: deskWords('composer.stop.name') })).disabled).toBe(false)
})
