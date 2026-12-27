// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen, waitFor, within } from '@testing-library/react'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { openDesk } from './render'
import en from '../../locales/en.json'
import { w, t } from '../src/i18n'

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
async function start(access = {}, reply: unknown = bots) {
  const posts: unknown[] = []
  const { user } = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      posts.push([path, z.object({ actionId: z.uuidv4(), input: z.unknown() }).parse(body).input])
      return { ok: true }
    }
    if (path.endsWith('/state')) return fixture.state
    if (path === '/m1/bots') return reply
    if (path === '/m1/sessions/s1/runs/run-3')
      return { id: 'run-3', sessionId: 's1', status: 'error', input: 'run weekly', result: 'check #3 failed' }
    throw Error('Unexpected request')
  }, { ...fixture.info.access, ...access })
  await user.click(screen.getByText(t('phone.tabs.bots')))
  await user.click(await screen.findByText('@봄'))
  await screen.findByTestId('bot-home-jobs')
  return { posts, user }
}

const home = () => within(screen.getByTestId('bot-home-jobs').closest<HTMLElement>('.bot-home')!)
const job = (name: string) => within(home().getAllByTestId('bot-home-job').find((card) => within(card).queryByText(name))!)
test('a manual run uses only the chosen name, toggling uses its stable key, sleep uses neither', async () => {
  const { posts, user } = await start()
  const prefix = '/m1/bots/' + encodeURIComponent('봄') + '/'
  for (const control of [() => job('weekly').getByTestId('bot-home-run'), () => job('weekly').getByRole('checkbox'), () => home().getByTestId('bot-home-sleep')]) {
    await waitFor(() => expect(control().matches(':disabled')).toBe(false))
    const before = posts.length
    await user.click(control())
    expect(posts).toHaveLength(before)
    await user.click(screen.getByText(w('confirm')))
    await waitFor(() => expect(posts).toHaveLength(before + 1))
  }
  expect(posts).toEqual([
    [prefix + 'run', { job: 'weekly' }],
    [prefix + 'disable', { job: 'w:app:s:weekly' }],
    [prefix + 'sleep', {}],
  ])
  expect(document.body.textContent).not.toMatch(/2026-12-16[T ]19/)
  await user.click(screen.getByText('@dev'))
  expect(screen.getByText(en['botHome.noJobs'])).toBeTruthy()
  expect(screen.queryByTestId('bot-home-run')).toBeNull()
})

test('a report opens its own run and a decided approval cannot be resubmitted', async () => {
  const { posts, user } = await start()
  await user.click(within(screen.getByTestId('bot-home-reports')).getByText('@봄'))
  await screen.findByText('check #3 failed')
  const needs = within(screen.getByTestId('bot-home-needs'))
  expect(needs.getByText('check commit')).toBeTruthy()
  await user.click(needs.getByText(en['automation.approvals.skip']))
  await screen.findByText(w('applied'))
  await user.click(needs.getByText(en['automation.approvals.run']))
  // The last host snapshot still contains the approval. Switching surfaces must not unlock it.
  await user.click(screen.getByTestId('sidebar-inbox'))
  await user.click(await screen.findByText('PR 5'))
  const run = screen.getByRole('button', { name: w('approveRun') })
  expect(run.matches(':disabled')).toBe(true)
  await user.click(run)
  expect(posts).toEqual([['/m1/bot-approvals/approval/skip', {}]])
})

test('what only the computer may do is not there', async () => {
  const { user } = await start()
  for (const id of ['bot-home-settings', 'bot-home-mute', 'bot-home-dry-run', 'bot-home-export', 'bot-home-copy', 'sidebar-add-bot', 'sidebar-reports'])
    expect(screen.queryByTestId(id), id).toBeNull()
  expect(screen.queryByText('👍')).toBeNull()
  await user.pointer({ keys: '[MouseRight]', target: screen.getAllByTestId('sidebar-bot')[0]! })
  expect(screen.getAllByRole('menuitem').map((item) => item.textContent)).toEqual([en['botHome.menu'], en['bot.menu.sleep']])
})

test('a reader’s bot is drawn with its controls disabled', async () => {
  const { posts } = await start({ execute: false, respond: false })
  for (const id of ['bot-home-run', 'bot-home-sleep']) for (const control of screen.getAllByTestId(id)) expect(control.matches(':disabled'), id).toBe(true)
  for (const box of home().getAllByRole('checkbox')) expect(box.matches(':disabled')).toBe(true)
  for (const button of within(screen.getByTestId('bot-home-needs')).getAllByRole('button')) expect(button.matches(':disabled')).toBe(true)
  expect(screen.getByText(w('hostOnly'))).toBeTruthy()
  expect(posts).toEqual([])
})

test('control characters in a bot are written out, and an older app’s bot shows no cost or permission', async () => {
  await start({}, { ...bots, approvals: [{ ...bots.approvals[0]!, what: 'open \u202Egpj.exe' }] })
  expect(screen.getByText('open \\u202Egpj.exe')).toBeTruthy()
  const facts = screen.getByTestId('bot-home-line').textContent
  expect(facts).not.toContain('$')
  expect(facts).not.toContain(en['bot.dialog.permission'])
  expect(screen.queryByTestId('bot-home-runs')).toBeNull()
})

test('a newer app’s bot shows its costs, its latest runs and why a schedule waits, by the computer’s clock', async () => {
  const run = { word: '', reason: '', at, times: 1 }
  await start({}, {
    ...bots,
    bots: [
      {
        ...independent,
        state: 'needsYou',
        detail: 'Which branch?',
        agent: 'Claude Code',
        permission: 'Read only',
        spent: 0.5,
        budget: 2,
        schedules: [{ ...schedule('daily'), what: 'Every day at 09:00', why: 'Held on purpose', last: { state: 'failed', at } }],
        runs: [
          { ...run, id: 'a', name: 'daily', state: 'failed', reason: 'Checks failed' },
          { ...run, id: 'b', name: 'weekly', state: 'a word of a later app' },
        ],
      },
      { ...independent, id: 's2', handle: 'dev', runs: [{ ...run, id: 'a', name: 'daily', state: 'done' }] },
    ],
  })
  const facts = screen.getByTestId('bot-home-line').textContent
  for (const fact of ['Read only', '$0.50', '$2.00']) expect(facts).toContain(fact)
  expect(home().getByText('Claude Code')).toBeTruthy()
  const jobs = screen.getByTestId('bot-home-jobs').textContent
  expect(jobs).toContain('Every day at 09:00')
  expect(jobs).toContain('Held on purpose')
  // Runs in a form this page does not know are left out, not guessed.
  expect(screen.queryByTestId('bot-home-runs')).toBeNull()
  const row = screen.getByText('@봄', { selector: '.sidebar *' }).closest<HTMLElement>('[data-testid],button')!
  expect(row.closest('.sidebar')!.textContent).toContain('Which branch?')
})
