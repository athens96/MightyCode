// @vitest-environment jsdom
// MC-514: a conversation that can show the flow asks for the flow's words while its reply is still on the way.
import { afterEach, expect, test, vi } from 'vitest'
import { cleanup, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { language } from '../src/i18n'
import { openDesk } from './render'

const asked = vi.hoisted(() => [] as string[])
vi.mock('../src/flowData', async (original) => {
  const real = await original<typeof import('../src/flowData')>()
  return {
    ...real,
    flowWords: (code: string) => {
      asked.push(code)
      return real.flowWords(code)
    },
  }
})
afterEach(cleanup)

const session = fixture.state.sessions[0]!
const detail = { protocol: 1, revision: session.revision, session, entries: [], permissions: [], queued: [] }

test('the words are asked for before the flow reply arrives, and only where the flow can be shown', async () => {
  const never = new Promise(() => {})
  const { user } = await openDesk(
    (_, _method, path) => (path === '/m1/state' ? fixture.state : path.endsWith('/mighty') ? never : detail),
    fixture.info.access,
    [...fixture.info.capabilities, 'flow'],
  )
  await user.click(screen.getByText(session.title))
  await vi.waitFor(() => expect(asked).toEqual([language]))
  cleanup()
  asked.length = 0
  const plain = await openDesk((_, _method, path) => (path === '/m1/state' ? fixture.state : detail))
  await plain.user.click(screen.getByText(session.title))
  await screen.findByRole('textbox')
  expect(asked).toEqual([])
})
