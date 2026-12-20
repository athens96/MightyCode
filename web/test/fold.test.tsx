// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen } from '@testing-library/react'
import { openDesk, mac } from './render'
import { t, w } from '../src/i18n'
import fixture from '../../native/contracts/fixtures/web-0.9.json'

afterEach(cleanup)

// MC-504: the menu and the list fold apart from each other, keep across sections and reconnects,
// and never touch browser storage.
test('the menu and the list fold separately and stay folded across sections and reconnects', async () => {
  const before = [JSON.stringify(localStorage), JSON.stringify(sessionStorage)]
  const { desk, user, container } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/bots')
      return {
        timeZone: 'UTC',
        paused: false,
        approvals: [],
        bots: [{ id: 's1', kind: 'workspace', handle: 'spring', state: 'idle', asleep: false, schedules: [] }],
        reports: [],
      }
    throw Error('unexpected request ' + path)
  })
  const frame = () => container.querySelector('main.frame')!
  const menu = () =>
    screen.getByRole('button', { name: w(frame().classList.contains('menu-folded') ? 'expandMenu' : 'collapseMenu') })
  const list = () => container.querySelector<HTMLButtonElement>('.listing > .fold')!

  expect(menu().getAttribute('aria-expanded')).toBe('true')
  expect(list().getAttribute('aria-label')).toBe(w('collapseList'))

  await user.click(menu())
  expect(frame().classList.contains('menu-folded')).toBe(true)
  expect(frame().classList.contains('list-folded')).toBe(false)
  expect(menu().getAttribute('aria-label')).toBe(w('expandMenu'))
  // A folded menu still names each section for screen readers and on hover.
  const workspaces = screen.getByRole('button', { name: t('sidebar.workspacesHeader') })
  expect(workspaces.getAttribute('title')).toBe(t('sidebar.workspacesHeader'))

  await user.click(list())
  expect(frame().classList.contains('list-folded')).toBe(true)
  expect(list().getAttribute('aria-expanded')).toBe('false')
  expect(list().getAttribute('aria-label')).toBe(w('expandList'))

  await user.click(menu())
  expect(frame().classList.contains('menu-folded')).toBe(false)
  expect(frame().classList.contains('list-folded')).toBe(true)

  // Another section's list is folded too, and its button opens it again.
  await user.click(screen.getByRole('button', { name: t('phone.tabs.bots') }))
  await screen.findByText('@spring')
  expect(list().getAttribute('aria-label')).toBe(w('expandList'))
  await user.click(list())
  expect(frame().classList.contains('list-folded')).toBe(false)

  await user.click(menu())
  desk.disconnect()
  await desk.select(mac)
  expect((await screen.findByRole('button', { name: w('expandMenu') })).getAttribute('aria-expanded')).toBe('false')
  expect(frame().classList.contains('list-folded')).toBe(false)
  expect([JSON.stringify(localStorage), JSON.stringify(sessionStorage)]).toEqual(before)
})
