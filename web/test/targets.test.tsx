// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen, waitFor } from '@testing-library/react'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import en from '../../locales/en.json'
import { openDesk } from './render'
import { w, t } from '../src/i18n'

afterEach(cleanup)
test('the target carries the pane and exact job key independently of the displayed names', async () => {
  const posts: unknown[] = []
  const job = { key: 'project:app:s:one', name: 'Review', enabled: true, own: true, runnable: true }
  const bot = { id: 's1', handle: 'helper', kind: 'workspace', state: 'idle', asleep: false, schedules: [job] }
  const { user } = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      posts.push(body)
      return { ok: true }
    }
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/bots') return { timeZone: 'UTC', paused: false, bots: [bot], reports: [], approvals: [] }
    throw new Error('unexpected request')
  })
  await user.click(screen.getByText(t('phone.tabs.bots')))
  await user.click(await screen.findByText('@helper'))
  await user.click(await screen.findByText(w('runNow')))
  await user.click(screen.getByText(w('confirm')))
  await waitFor(() => expect(posts).toHaveLength(1))
  expect(posts[0]).toEqual({
    actionId: expect.any(String),
    input: { job: 'Review' },
    bot: { paneId: 's1', jobKey: job.key },
  })
})

test('an invalid loop cost cannot reach the host, a lower limit is submitted in USD', async () => {
  const goal = 'Test billing caps'
  const limits = { maxIterations: 4, maxMinutes: 30, maxCostUsd: 1.25 }
  const draft = {
    id: 'draft',
    goal,
    workspaceId: 'w1',
    limits,
    criteria: [{ id: 'c1', level: 'L2', status: 'pending', text: 'Check' }],
  }
  const posts: unknown[] = []
  const { user } = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      posts.push(z.object({ input: z.unknown() }).parse(body).input)
      if (path === '/m1/loops/draft') return draft
      return {
        ...draft,
        id: 'new-loop',
        paneId: 's1',
        title: 'Test caps',
        state: 'running',
        phase: 'goal',
        iterations: [],
        costUsd: 0,
      }
    }
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/loops') return { enabled: true, loops: [] }
    throw new Error('unexpected request')
  })
  await user.click(screen.getByText(t('loop.ui.tab')))
  await user.click(await screen.findByTestId('sidebar-start-loop'))
  await user.type(await screen.findByLabelText(en['loop.ui.create.goal']), goal)
  await user.click(screen.getByText(w('draft')))
  const cost = await screen.findByRole('spinbutton', { name: (name) => name.startsWith(w('maxCost')) })
  const start = screen.getByText(en['loop.ui.create.start'])
  for (const value of ['0', '1.26']) {
    await user.clear(cost)
    await user.type(cost, value)
    expect(start.matches(':disabled')).toBe(true)
    expect(screen.getByText(w('costRange'))).toBeTruthy()
    await user.click(start)
    expect(posts).toHaveLength(1)
  }
  await user.clear(cost)
  await user.type(cost, '0.75')
  await user.click(start)
  await waitFor(() => expect(posts).toHaveLength(2))
  expect(posts[1]).toMatchObject({ limits: { ...limits, maxCostUsd: 0.75 } })
})
