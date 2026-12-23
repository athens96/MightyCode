// @vitest-environment jsdom
// The input box's code is a file of its own. When it cannot be had, the conversation and the draft stay and the page offers it again.
import { afterEach, expect, test, vi } from 'vitest'
import { cleanup, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { w } from '../src/i18n'
import { mac, openDesk } from './render'

vi.mock('../src/DeskComposer', () => {
  throw new Error('Failed to fetch dynamically imported module')
})
afterEach(cleanup)

test('an input box that cannot load leaves the conversation and the draft', async () => {
  const session = fixture.state.sessions[0]!
  const { user, desk } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/sessions/s1')
      return { protocol: 1, revision: 1, session, entries: [{ id: 'e', kind: 'assistant', text: 'still here', timestamp: session.updatedAt }], permissions: [], queued: [] }
    throw Error('unexpected read ' + path)
  })
  const key = mac.serverId + ' /m1/sessions/s1/submit'
  desk.drafts.set(key, { text: 'kept' })
  await user.click(screen.getByText(session.title))
  expect(await screen.findByText(w('screenUnavailable'))).toBeTruthy()
  expect(screen.getByText('still here')).toBeTruthy()
  await user.click(screen.getByRole('button', { name: w('tryAgain') }))
  expect(await screen.findByText(w('screenUnavailable'))).toBeTruthy()
  expect(desk.drafts.get(key)?.text).toBe('kept')
})
