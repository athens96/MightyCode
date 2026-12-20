// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen, waitFor } from '@testing-library/react'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { openDesk } from './render'
import { date, w, t } from '../src/i18n'

const at = '2026-12-16T19:00:00+09:00'
const schedule = (name: string) => ({
  key: 'w:app:s:' + name,
  name,
  enabled: true,
  own: true,
  runnable: true,
  next: at,
})
const independent = {
  id: 's1',
  handle: '봄',
  kind: 'independent',
  state: 'idle',
  asleep: false,
  schedules: [schedule('daily'), schedule('weekly')],
}
const bots = {
  timeZone: 'UTC+09:00',
  paused: false,
  bots: [
    independent,
    { ...independent, id: 's2', handle: 'dev', kind: 'workspace', workspace: 'Atlas', schedules: [] },
  ],
  approvals: [
    {
      id: 'approval',
      paneId: 's1',
      handle: '봄',
      rule: 'issue',
      type: 'pr',
      subject: 'PR 5',
      what: 'check commit',
      at,
    },
  ],
  reports: [
    { id: 'r', handle: '봄', pane: 's1', at, status: 'failed', summary: 'failed check', items: [], runId: 'run-3' },
  ],
}
afterEach(cleanup)
async function start() {
  const posts: unknown[] = []
  const { user } = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      posts.push([path, z.object({ actionId: z.uuidv4(), input: z.unknown() }).parse(body).input])
      return { ok: true }
    }
    if (path.endsWith('/state')) return fixture.state
    if (path === '/m1/bots') return bots
    if (path === '/m1/sessions/s1/runs/run-3')
      return { id: 'run-3', sessionId: 's1', status: 'error', input: 'run weekly', result: 'check #3 failed' }
    throw Error('Unexpected request')
  })
  await user.click(screen.getByText(t('phone.tabs.bots')))
  await user.click(await screen.findByText('@봄'))
  return { posts, user }
}

test('a manual run uses only the chosen name, toggling uses its stable key, sleep uses neither', async () => {
  const { posts, user } = await start()
  const prefix = '/m1/bots/' + encodeURIComponent('봄') + '/'
  expect(screen.getByText(/UTC\+09:00/)).toBeTruthy()
  await user.selectOptions(screen.getByLabelText(w('schedules')), 'w:app:s:weekly')
  for (const title of ['runNow', 'disableJob', 'sleep'] as const) {
    await user.click(screen.getByText(w(title)))
    await user.click(screen.getByText(w('confirm')))
    await waitFor(() => expect(screen.getByText(w('runNow')).closest('button')?.disabled).toBe(false))
  }
  expect(posts).toEqual([
    [prefix + 'run', { job: 'weekly' }],
    [prefix + 'disable', { job: 'w:app:s:weekly' }],
    [prefix + 'sleep', {}],
  ])
  expect(screen.getByText(w('next')).nextElementSibling?.textContent).toBe(date(at))
  expect(screen.queryByText(/2026-12-16[T ]19/)).toBeNull()
  await user.click(screen.getByText('@dev'))
  expect(screen.getByText(w('noSchedules'))).toBeTruthy()
  expect(screen.getByText(w('runNow')).closest('button')?.disabled).toBe(true)
})

test('a report links to its own run and a decided approval cannot be resubmitted', async () => {
  const { posts, user } = await start()
  await user.click(screen.getByText(w('original')))
  await screen.findByText('check #3 failed')
  await user.click(screen.getByText(w('skipJob')))
  await screen.findByText(w('applied'))
  await user.click(screen.getByText(w('approveRun')))
  expect(posts).toEqual([['/m1/bot-approvals/approval/skip', {}]])
})
