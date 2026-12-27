// @vitest-environment jsdom
// The flow view's code is a separate file the page fetches on first use. When it cannot be had (a deploy replaced it, the network
// dropped), the pane falls back to the conversation with a note, instead of an empty page.
import { afterEach, expect, test, vi } from 'vitest'
import { cleanup, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { w } from '../src/i18n'
import { flowReply } from './flowFixture'
import { deskWords, openDesk } from './render'

vi.mock('../src/Flow', () => {
  throw new Error('Failed to fetch dynamically imported module')
})
vi.spyOn(console, 'error').mockImplementation(() => {})
afterEach(() => cleanup())

test('a flow view that cannot load leaves the conversation and says so', async () => {
  const session = fixture.state.sessions[0]!
  const detail = { protocol: 1, revision: session.revision, session, entries: [{ id: 'e1', kind: 'assistant', text: 'bubble text', timestamp: session.updatedAt }], permissions: [], queued: [] }
  const { user } = await openDesk(
    (_, method, path) => {
      if (method === 'POST') throw new Error('unexpected command')
      if (path === '/m1/state') return fixture.state
      if (path === '/m1/sessions/s1') return detail
      if (path === '/m1/sessions/s1/mighty') return { ...flowReply, revision: session.revision, session: { ...flowReply.session, id: 's1' } }
      throw new Error('unexpected read ' + path)
    },
    fixture.info.access,
    [...fixture.info.capabilities, 'flow'],
  )
  await user.click(screen.getByText(session.title))
  expect(await screen.findByText('bubble text')).toBeTruthy()
  expect(screen.getByText(w('flowUnavailable'))).toBeTruthy()
  expect(screen.queryByRole('group', { name: w('viewSwitch') })).toBeNull()
  expect(await screen.findByRole('textbox', { name: deskWords('composer.input.name') })).toBeTruthy()
})
