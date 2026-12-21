// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { CodeForm } from '../src/AddComputer'
import { Desk } from '../src/desk'
import { w } from '../src/i18n'
import { Shell } from '../src/Shell'
import { openDesk } from './render'

// Exercise deployed-page behaviour even in a local build, where the release ID is empty.
vi.mock('../src/update', async (original) => {
  const update = await original<typeof import('../src/update')>()
  return { ...update, pageUpdates: update.updatesForPage('aaa111') }
})

const reload = vi.fn()
beforeEach(() => {
  vi.stubGlobal('location', { reload })
  vi.stubGlobal('fetch', async () => new Response(null, { headers: { 'X-Mighty-Build': 'bbb222' } }))
})

function visibility(state: DocumentVisibilityState) {
  Object.defineProperty(document, 'visibilityState', { configurable: true, value: state })
  act(() => {
    document.dispatchEvent(new Event('visibilitychange'))
  })
}

afterEach(() => {
  cleanup()
  visibility('visible')
  vi.unstubAllGlobals()
  reload.mockClear()
})

test('disconnecting hides the draft but still leaves the update to the user', async () => {
  const session = fixture.state.sessions[0]!
  const { user } = await openDesk((_, __, path) =>
    path === '/m1/state' ? fixture.state : { protocol: 1, revision: session.revision, session, entries: [], permissions: [], queued: [] },
  )
  await user.click(screen.getByText(session.title))
  await user.type(await screen.findByRole('textbox'), 'send later')
  await user.click(screen.getByRole('button', { name: w('disconnect') }))
  expect(screen.queryByRole('textbox')).toBeNull()
  const update = await screen.findByRole('button', { name: w('updateNow') })
  visibility('hidden')
  expect(reload).not.toHaveBeenCalled()
  visibility('visible')
  await user.click(update)
  expect(reload).toHaveBeenCalledTimes(1)
})

test('a partially typed code delays a hidden update until cleared, while the default browser name does not', async () => {
  const user = userEvent.setup()
  const desk = new Desk(async () => {
    throw new Error('no computer')
  })
  const start = (
    <>
      <input name="name" defaultValue={w('web')} />
      <CodeForm submit={() => {}} />
    </>
  )
  render(<Shell desk={desk} computers={[]} start={start} content={() => null} />)
  const code = screen.getByLabelText(w('code'))
  await user.type(code, '12345')
  expect(code).toHaveProperty('value', '1234-5')
  await screen.findByRole('button', { name: w('updateNow') })
  visibility('hidden')
  expect(reload).not.toHaveBeenCalled()
  visibility('visible')
  await user.clear(code)
  visibility('hidden')
  expect(reload).toHaveBeenCalledTimes(1)
})
