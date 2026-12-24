// @vitest-environment jsdom
// MC-501: Send stays locked while a lost reply is checked, also on a form the user left and came back to while the request was
// on its way (desk.drafts holds the request; the form on screen reads it).
import { afterEach, expect, test } from 'vitest'
import { act, cleanup, renderHook, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { w } from '../src/i18n'
import { Failure } from '../src/protocol'
import { useDraft, type Screen } from '../src/ui'
import { openDesk, primary } from './render'

afterEach(() => cleanup())

const [first, second] = fixture.state.sessions
const detail = (session: typeof first) => ({ protocol: 1, revision: session!.revision, session, entries: [], permissions: [], queued: [] })

test('Send stays locked when the reply is lost after the user looked at another window and came back', async () => {
  const reply = Promise.withResolvers<unknown>()
  const lookup = Promise.withResolvers<unknown>()
  const posts: string[] = []
  const { user } = await openDesk((_, method, path) => {
    if (method === 'POST') {
      posts.push(path)
      return posts.length === 1 ? reply.promise : { accepted: 'queued' }
    }
    if (path.startsWith('/m1/requests/')) return lookup.promise
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/sessions/s1') return detail(first)
    if (path === '/m1/sessions/s2') return detail(second)
    throw new Error('unexpected request ' + path)
  })
  await user.click(screen.getByText(first!.title))
  await user.type(await screen.findByRole('textbox'), 'do it once')
  await user.click(primary())
  expect(posts).toEqual(['/m1/sessions/s1/submit'])

  // The computer is slow. The user looks at another window and comes back.
  await user.click(screen.getByText(second!.title))
  await screen.findByRole('textbox')
  await user.click(screen.getByText(first!.title))
  expect(await screen.findByRole('textbox')).toHaveProperty('value', 'do it once')

  // The request times out without a reply (relay.ts: Failure('slow')): its receipt is now being checked.
  await act(async () => reply.reject(new Failure('slow')))
  expect(screen.getByText(w('unknown'))).toBeTruthy() // the receipt row says the result is unknown
  const send = primary()
  await user.click(send)
  expect(screen.queryByText(w('sendLocked', { check: w('checkAgain'), dismiss: w('dismiss') }))).toBeTruthy()
  expect(send.disabled).toBe(true)
  expect(posts).toHaveLength(1)
})

test('two sends of one draft before the page draws again send one request', async () => {
  const { desk } = await openDesk(() => fixture.state)
  const view = desk.snapshot() as Screen['view']
  const { result } = renderHook(() => useDraft({ desk, view }, '/m1/sessions/s1/submit'))
  const reply = Promise.withResolvers<string>()
  let sent = 0
  const work = () => {
    sent++
    return reply.promise
  }
  const { send } = result.current
  await act(async () => {
    const one = send(work)
    const two = send(work)
    reply.resolve('taken')
    expect(await two).toBeUndefined()
    expect(await one).toBe('taken')
  })
  expect(sent).toBe(1)
})
