// @vitest-environment jsdom
// MC-523: a request says where it was sent from; a source this page does not know is left out, never an error.
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { date, w } from '../src/i18n'
import { openDesk } from './render'

afterEach(cleanup)

const session = fixture.state.sessions[0]!

test('each request says where it was sent from', async () => {
  const sources = [{ kind: 'phone', name: 'Galaxy' }, { kind: 'desktop' }, undefined, { kind: 'watch', name: 'x' }, 'phone']
  const entries = sources.map((source, i) => ({
    id: 'e' + i, kind: 'user', text: 'request ' + i, timestamp: session.updatedAt, ...(source === undefined ? {} : { source }),
  }))
  const detail = { protocol: 1, revision: session.revision, session, entries, permissions: [], queued: [] }
  const { user, container } = await openDesk((_, __, path) => (path === '/m1/state' ? fixture.state : detail))
  await user.click(screen.getByText(session.title))
  await screen.findByText('request 4')
  const at = date(session.updatedAt)
  expect([...container.querySelectorAll('.turn small')].map((small) => small.textContent)).toEqual([
    w('fromPhone') + ' · Galaxy · ' + at,
    w('fromDesktop') + ' · ' + at,
    at,
    at,
    at,
  ])
})
