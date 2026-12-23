// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen } from '@testing-library/react'
import { openDesk, mac } from './render'
import { t, w } from '../src/i18n'
import fixture from '../../native/contracts/fixtures/web-0.9.json'

afterEach(cleanup)

// MC-504, MC-524: one button hides the one sidebar; it stays hidden across sections and reconnects, and browser storage is not touched.
test('the sidebar folds with one button and stays folded across sections and reconnects', async () => {
  const before = [JSON.stringify(localStorage), JSON.stringify(sessionStorage)]
  const { desk, user, container } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/bots') return { timeZone: 'UTC', paused: false, approvals: [], bots: [], reports: [] }
    throw Error('unexpected request ' + path)
  })
  const frame = () => container.querySelector('main.frame')!
  const button = () => screen.getByRole('button', { name: w(frame().classList.contains('folded') ? 'expandMenu' : 'collapseMenu') })
  expect(button().getAttribute('aria-expanded')).toBe('true')
  expect(button().getAttribute('aria-controls')).toBe(container.querySelector('aside.side')!.id)
  expect(screen.getAllByRole('button', { name: w('collapseMenu') })).toHaveLength(1)

  await user.click(button())
  expect(frame().classList.contains('folded')).toBe(true)
  expect(button().getAttribute('aria-expanded')).toBe('false')
  desk.disconnect()
  await desk.select(mac)
  expect((await screen.findByRole('button', { name: w('expandMenu') })).getAttribute('aria-expanded')).toBe('false')
  await user.click(button())
  await screen.findByTestId('sidebar')
  await user.click(screen.getByText(t('phone.tabs.bots')))
  expect(frame().classList.contains('folded')).toBe(false)
  expect([JSON.stringify(localStorage), JSON.stringify(sessionStorage)]).toEqual(before)
})
