// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { Desk } from '../src/desk'
import { w } from '../src/i18n'
import { session } from '../src/protocol'
import { Workspaces } from '../src/Workspaces'
import { mac } from './render'

afterEach(cleanup)

test('workspace search groups each window once and reuses the ordering as the query changes', async () => {
  const desk = new Desk(async () => ({
    close() {},
    request: async (_, path) => (path === '/m1/info' ? fixture.info : fixture.state),
  }))
  await desk.select(mac)
  const view = desk.snapshot()
  if (view.kind !== 'online') throw new Error('not online')

  const workspaces = Array.from({ length: 24 }, (_, i) => ({ id: 'w' + i, name: 'Team ' + i }))
  const base = session.parse(fixture.state.sessions[0])
  let lookups = 0
  const sessions = Array.from({ length: 96 }, (_, i) => ({
    ...base,
    id: 's' + i,
    title: 'Run ' + i,
    updatedAt: new Date(Date.UTC(2026, 11, 16, 6, i)).toISOString(),
    get workspaceId() {
      lookups++
      return i < 92 ? 'w' + (i % 23) : 'outside'
    },
  }))
  const data = { ...view.data, workspaces, sessions }
  const props = { desk, view: { ...view, data }, route: { section: 'workspaces' as const }, go() {} }
  const { container, rerender } = render(<Workspaces screen={props} />)
  const titles = () => [...container.querySelectorAll('.window strong')].map((el) => el.textContent)
  expect(titles()).toHaveLength(92)
  expect(titles().slice(0, 4)).toEqual(['Run 69', 'Run 46', 'Run 23', 'Run 0'])
  const initialLookups = lookups
  const search = screen.getByRole('searchbox')
  fireEvent.change(search, { target: { value: '  TEAM 0 run 46  ' } })
  expect(titles()).toEqual(['Run 46'])
  fireEvent.change(search, { target: { value: 'Team 23' } })
  expect(screen.getByText(w('noWindows'))).toBeTruthy()
  fireEvent.change(search, { target: { value: 'Run 95' } })
  expect(screen.getByText(w('noMatch'))).toBeTruthy()
  expect(lookups).toBeLessThanOrEqual(sessions.length * 2)
  expect(lookups).toBe(initialLookups)

  const moved = { ...sessions[95]!, workspaceId: 'w23' }
  const updated = { ...data, sessions: [...sessions.slice(0, 95), moved] }
  rerender(<Workspaces screen={{ ...props, view: { ...view, data: updated } }} />)
  expect(screen.getByText('Team 23')).toBeTruthy()
  expect(titles()).toEqual(['Run 95'])
})
