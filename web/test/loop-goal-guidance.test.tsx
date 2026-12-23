// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, fireEvent, screen } from '@testing-library/react'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import en from '../../locales/en.json'
import { language, t, w } from '../src/i18n'
import { openDesk } from './render'

afterEach(cleanup)

async function createLoop() {
  const posts: unknown[] = []
  const { user } = await openDesk((_, method, path, body) => {
    if (method === 'POST' && path === '/m1/loops/draft') {
      const { input } = z.object({ input: z.object({ goal: z.string(), workspaceId: z.string() }) }).parse(body)
      posts.push(input)
      return { ...input, id: 'draft', criteria: [], limits: { maxIterations: 3, maxCostUsd: 5, maxMinutes: 30 } }
    }
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/loops') return { enabled: true, loops: [] }
    throw Error('Unexpected request')
  })
  await user.click(screen.getByText(t('loop.ui.tab')))
  await user.click(await screen.findByText(en['loop.ui.startButton']))
  const goal = await screen.findByLabelText(en['loop.ui.create.goal'])
  const review = screen.getByRole('button', { name: w('draft') })
  return { user, posts, goal, review }
}

test('loop goals explain their character limit and accept exactly 20,000 Unicode characters', async () => {
  const { user, posts, goal, review } = await createLoop()
  const valid = '가'.repeat(19999) + '🌱'
  fireEvent.change(goal, { target: { value: valid + 'a' } })
  expect(review).toHaveProperty('disabled', true)
  expect(screen.queryByText(w('tooLong'))).toBeNull()
  const warning = screen.getByRole('alert')
  expect(warning.textContent).toContain((20000).toLocaleString(language))
  expect(goal.getAttribute('aria-describedby')).toBe(warning.id)
  expect(goal.getAttribute('aria-invalid')).toBe('true')
  await user.click(review)
  expect(posts).toEqual([])

  fireEvent.change(goal, { target: { value: '  ' + valid + '  ' } })
  expect(review).toHaveProperty('disabled', false)
  expect(screen.queryByRole('alert')).toBeNull()
  expect(goal.hasAttribute('aria-invalid')).toBe(false)
  expect(goal.hasAttribute('aria-describedby')).toBe(false)
  await user.click(review)
  await screen.findByText(w('draftPolicy'))
  expect(posts).toEqual([{ workspaceId: 'w1', goal: valid }])
})

test('a short goal with an invisible null character identifies the character to remove', async () => {
  const { goal, review } = await createLoop()
  fireEvent.change(goal, { target: { value: 'short\0goal' } })
  expect(review).toHaveProperty('disabled', true)
  expect(screen.getByRole('alert').textContent).toContain('U+0000')
  fireEvent.change(goal, { target: { value: 'short goal' } })
  expect(review).toHaveProperty('disabled', false)
  expect(screen.queryByRole('alert')).toBeNull()
})
