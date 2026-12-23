// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { act, cleanup, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { t, w } from '../src/i18n'
import { Failure } from '../src/protocol'
import { openDesk, primary } from './render'

afterEach(cleanup)

const session = fixture.state.sessions[0]!
const entry = (id: string, text = id) => ({ id, text, kind: 'assistant', timestamp: session.updatedAt })
const detail = { protocol: 1, revision: session.revision, session, entries: [], permissions: [], queued: [] }

test('a failed detail refresh hides the composer and retry restores the unsent draft only in that window', async () => {
  let unavailable = false
  const posts: unknown[] = []
  const { user } = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      posts.push(body)
      return { accepted: 'queued' }
    }
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/sessions/s2') return { ...detail, session: fixture.state.sessions[1] }
    if (unavailable) throw new Failure('timeout')
    return detail
  })
  await user.click(screen.getByText(session.title))
  await user.type(await screen.findByRole('textbox'), 'keep this draft')
  unavailable = true
  await user.click(screen.getByLabelText(w('refresh')))
  await screen.findByText(w('timeout'))
  expect(screen.queryByRole('textbox')).toBeNull()
  expect(screen.queryByTestId('composer-primary')).toBeNull()
  unavailable = false
  await user.click(screen.getByText(w('tryAgain')))
  expect(await screen.findByRole('textbox')).toHaveProperty('value', 'keep this draft')
  await user.click(screen.getByText('Check'))
  expect(await screen.findByRole('textbox')).toHaveProperty('value', '')
  expect(posts).toEqual([])
})

test('retrying a failed read during submission keeps the draft locked until its reply arrives', async () => {
  const reply = Promise.withResolvers<unknown>()
  let posts = 0
  let reads = 0
  const { user } = await openDesk((_, method, path) => {
    if (method === 'POST') {
      posts++
      return reply.promise
    }
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/sessions/s1' && ++reads === 2) throw new Failure('timeout')
    return detail
  })
  await user.click(screen.getByText(session.title))
  await user.type(await screen.findByRole('textbox'), 'send once')
  await user.click(primary())
  await user.click(screen.getByLabelText(w('refresh')))
  await user.click(await screen.findByText(w('tryAgain')))
  const composer = await screen.findByRole('textbox')
  // The text only reads while locked, so it keeps focus (MC-515).
  expect(composer).toHaveProperty('readOnly', true)
  expect(composer).toHaveProperty('value', 'send once')
  await user.click(primary())
  reply.resolve({ accepted: 'queued' })
  await screen.findByText(w('taskQueued'))
  expect(composer).toHaveProperty('value', '')
  expect(posts).toBe(1)
})

test('new messages preserve the middle of a conversation while its earlier page is loading', async () => {
  const earlier = Promise.withResolvers<unknown>()
  let revision = session.revision
  const { user, desk } = await openDesk((_, __, path) => {
    const current = { ...session, revision }
    if (path === '/m1/state') return { ...fixture.state, sessions: [current] }
    if (path === '/m1/sessions/s1/entries?before=second&limit=50') return earlier.promise
    if (path !== '/m1/sessions/s1') throw new Error('unexpected request')
    const entries =
      revision === session.revision
        ? [entry('second'), entry('third', 'partial')]
        : [entry('third', 'complete'), entry('fourth')]
    return { ...detail, revision, session: current, entries, hasOlder: true }
  })
  await user.click(screen.getByText(session.title))
  await user.click(await screen.findByText(w('older')))
  revision++
  await act(() => desk.refresh(false))
  await screen.findByText('fourth')
  earlier.resolve({ entries: [entry('first')], hasMore: false })
  await screen.findByText('first')
  expect(screen.getAllByText(/^(first|second|partial|complete|fourth)$/).map((e) => e.textContent)).toEqual([
    'first',
    'second',
    'complete',
    'fourth',
  ])
  expect(screen.queryByText(w('older'))).toBeNull()
})

test.each(['disjoint', 'complete'])(
  'a delayed earlier page cannot splice old messages into a %s snapshot',
  async (kind) => {
    const earlier = Promise.withResolvers<unknown>()
    let revision = session.revision
    const { user, desk } = await openDesk((_, __, path) => {
      const current = { ...session, revision }
      if (path === '/m1/state') return { ...fixture.state, sessions: [current] }
      if (path === '/m1/sessions/s1/entries?before=old&limit=50') return earlier.promise
      const initial = revision === session.revision
      const hasOlder = initial || kind === 'disjoint'
      const entries = initial ? [entry('old')] : [entry(hasOlder ? 'other' : 'old', 'new')]
      return { ...detail, revision, session: current, entries, hasOlder }
    })
    await user.click(screen.getByText(session.title))
    await user.click(await screen.findByText(w('older')))
    revision++
    await act(() => desk.refresh(false))
    await screen.findByText('new')
    await act(async () => earlier.resolve({ entries: [entry('obsolete')], hasMore: false }))
    expect(screen.queryByText('obsolete')).toBeNull()
    expect(screen.queryByText('old')).toBeNull()
    if (kind === 'disjoint') expect(screen.getByText(w('older'))).toHaveProperty('disabled', false)
    else expect(screen.queryByText(w('older'))).toBeNull()
  },
)
