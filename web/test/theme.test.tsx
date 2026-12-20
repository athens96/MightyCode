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

// MC-506: the menu's theme button turns the page light, dark, or back to the system's choice.
test('the theme button cycles system, light and dark and sets the page theme', async () => {
  const { user } = await openDesk((_, __, path) => (path === '/m1/state' ? fixture.state : undefined))
  const root = document.documentElement
  const button = () => screen.getByRole('button', { name: new RegExp('^' + w('theme') + ': ') })
  expect(button().getAttribute('aria-label')).toBe(w('theme') + ': ' + w('themeSystem'))
  await user.click(button())
  expect(button().getAttribute('aria-label')).toBe(w('theme') + ': ' + w('themeLight'))
  expect(root.dataset.theme).toBe('light')
  await user.click(button())
  expect(button().getAttribute('aria-label')).toBe(w('theme') + ': ' + w('themeDark'))
  expect(root.dataset.theme).toBe('dark')
  await user.click(button())
  expect(button().getAttribute('aria-label')).toBe(w('theme') + ': ' + w('themeSystem'))
  expect(localStorage.length + sessionStorage.length).toBe(0)
})
