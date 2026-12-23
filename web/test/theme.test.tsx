// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen } from '@testing-library/react'
import { w } from '../src/i18n'
import { choose } from '../src/theme'
import { openDesk } from './render'
import fixture from '../../native/contracts/fixtures/web-0.9.json'

afterEach(() => {
  cleanup()
  choose('system')
})

// MC-506, MC-524: the sidebar's own button turns the page light or dark; the one beside it goes back to the system's choice.
test('the theme buttons switch light and dark, go back to the system, and set the page theme', async () => {
  const { user } = await openDesk((_, __, path) => (path === '/m1/state' ? fixture.state : undefined))
  const root = document.documentElement
  const toggle = () => screen.getByTestId('theme-toggle')
  const system = () => screen.getByRole('button', { name: w('theme') + ': ' + w('themeSystem') })
  expect(system().getAttribute('aria-pressed')).toBe('true')
  const first = root.dataset.theme === 'dark' ? 'light' : 'dark'
  await user.click(toggle())
  expect(root.dataset.theme).toBe(first)
  expect(system().getAttribute('aria-pressed')).toBe('false')
  await user.click(toggle())
  expect(root.dataset.theme).toBe(first === 'dark' ? 'light' : 'dark')
  await user.click(system())
  expect(system().getAttribute('aria-pressed')).toBe('true')
  expect(localStorage.length + sessionStorage.length).toBe(0)
})
