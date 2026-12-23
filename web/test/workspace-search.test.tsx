// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen, within } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { deskWords, openDesk } from './render'

afterEach(cleanup)

// MC-524: the sidebar is the app's own, and so is its search: it finds a workspace by its name.
test('the sidebar lists each window once under its workspace, and its search narrows the workspaces', async () => {
  const base = fixture.state.sessions[0]!
  const workspaces = [
    { id: 'w0', name: 'Atlas' },
    { id: 'w1', name: 'Pluto' },
    { id: 'w2', name: 'Pluto docs' },
  ]
  const sessions = Array.from({ length: 12 }, (_, i) => ({ ...base, id: 's' + i, title: 'Run ' + i, workspaceId: 'w' + (i % 2) }))
  const { user } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return { ...fixture.state, workspaces, sessions }
    throw Error('unexpected read ' + path)
  })
  const groups = () => screen.queryAllByTestId('sidebar-workspace')
  const panes = (group: HTMLElement) => within(group).queryAllByTestId('sidebar-pane').map((row) => row.dataset.sessionId)
  expect(groups().map((group) => group.dataset.workspaceId)).toEqual(['w0', 'w1', 'w2'])
  expect(groups().map((group) => panes(group).length)).toEqual([6, 6, 0])
  expect(new Set(groups().flatMap(panes)).size).toBe(12)

  const search = within(screen.getByTestId('sidebar')).getByRole('searchbox')
  await user.type(search, 'plut')
  expect(groups().map((group) => group.dataset.workspaceId)).toEqual(['w1', 'w2'])
  await user.clear(search)
  await user.type(search, 'saturn')
  expect(groups()).toEqual([])
  expect(screen.getByText(deskWords('sidebar.noSearchResults'))).toBeTruthy()
})
