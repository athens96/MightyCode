// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest'
import { act, cleanup, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { date } from '../src/i18n'
import * as ui from '../src/ui'
import { openDesk } from './render'

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

test('a streaming update renders only the message that changed, even with fresh objects from the host', async () => {
  const text = vi.spyOn(ui, 'Text')
  const session = fixture.state.sessions[0]!
  let revision = session.revision
  const { user, desk } = await openDesk((_, __, path) => {
    const current = { ...session, revision }
    if (path === '/m1/state') return { ...fixture.state, sessions: [current] }
    if (path !== '/m1/sessions/s1') throw new Error('unexpected request')
    const entries = Array.from({ length: 80 }, (_, i) => ({
      id: String(i),
      text: i === 79 ? 'answer ' + revision : 'message ' + i,
      kind: 'assistant',
      timestamp: session.updatedAt,
    }))
    return { protocol: 1, session: current, revision, entries, hasOlder: true, permissions: [], queued: [] }
  })
  await user.click(screen.getByText(session.title))
  await screen.findByText('answer ' + revision)
  text.mockClear()

  revision++
  await act(() => desk.refresh(false))
  await screen.findByText('answer ' + revision)
  expect(screen.getByText('message 0')).toBeTruthy()
  expect(screen.queryByText('answer ' + session.revision)).toBeNull()
  expect(text).toHaveBeenCalledTimes(1)
  expect(text.mock.calls[0]?.[0].children).toBe('answer ' + revision)

  text.mockClear()
  await act(() => desk.refresh(false))
  expect(text).not.toHaveBeenCalled()
})

test('an unchanged message body still gets the latest speaker and timestamp', async () => {
  let session = fixture.state.sessions[0]!
  const { user, desk, container } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return { ...fixture.state, sessions: [session] }
    const entries = [{ id: 'same', kind: 'assistant', text: 'unchanged', timestamp: session.updatedAt }]
    return { protocol: 1, session, revision: session.revision, entries, permissions: [], queued: [] }
  })
  await user.click(screen.getByText(session.title))
  await screen.findByText('unchanged')
  expect(container.querySelector('.turn strong')?.textContent).toBe(session.provider)
  session = { ...session, provider: 'another agent', updatedAt: '2026-12-17T15:00:00Z', revision: session.revision + 1 }
  await act(() => desk.refresh(false))
  expect(container.querySelector('.turn strong')?.textContent).toBe(session.provider)
  expect(container.querySelector('.turn small')?.textContent).toBe(date(session.updatedAt))
})
