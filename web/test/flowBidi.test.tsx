// @vitest-environment jsdom
// The flow view writes bidi control characters out as the conversation does (ui.tsx literal()), so a file name or a message
// cannot be disguised in the diagram either.
import { afterEach, beforeAll, expect, test } from 'vitest'
import { cleanup, screen, within } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { w } from '../src/i18n'
import { flowReply } from './flowFixture'
import { roomForDiagram } from './flowSetup'
import { openDesk } from './render'

beforeAll(() => roomForDiagram())
afterEach(() => cleanup())

const disguised = 'report\u202Etxt.exe'
const session = fixture.state.sessions[0]!

test('a disguised file name reads the same in the flow as in the conversation', async () => {
  const detail = {
    protocol: 1, revision: session.revision, session, permissions: [], queued: [], changes: [disguised],
    entries: [{ id: 'e1', kind: 'assistant', text: 'I wrote ' + disguised, timestamp: session.updatedAt }],
  }
  const wire = JSON.parse(JSON.stringify(flowReply))
  wire.session.id = 's1'
  wire.session.graphRuns[0].finalOutput = 'I wrote ' + disguised
  wire.session.graphRuns[0].resultEntries[0].text = 'I wrote ' + disguised
  wire.mighty.timeline[0].result = 'I wrote ' + disguised
  wire.mighty.blocks['5:run-1:agent:a1'].title = disguised
  wire.mighty.blocks['5:run-1:agent:a1'].flow.card.title = disguised
  const { user, container } = await openDesk(
    (_, __, path) => {
      if (path === '/m1/state') return fixture.state
      if (path === '/m1/sessions/s1') return detail
      if (path === '/m1/sessions/s1/mighty') return { ...wire, revision: session.revision }
      throw new Error('unexpected read ' + path)
    },
    fixture.info.access,
    [...fixture.info.capabilities, 'flow'],
  )
  await user.click(screen.getByText(session.title))
  await screen.findByTestId('mighty-diagram', {}, { timeout: 15000 })
  const flowText = container.querySelector('.desk-flow')!.textContent ?? ''
  const raw = (text: string) => (text.match(/\u202e/g) ?? []).length
  const escaped = (text: string) => (text.match(/\\u202E/g) ?? []).length
  await user.click(within(screen.getByRole('group', { name: w('viewSwitch') })).getByText(w('chatView')))
  await screen.findByText(/I wrote/)
  const chatText = container.querySelector('.transcript')!.textContent ?? ''
  expect(raw(chatText)).toBe(0)
  expect(raw(flowText)).toBe(0)
})
