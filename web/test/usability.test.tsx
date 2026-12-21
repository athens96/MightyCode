// @vitest-environment jsdom
// MC-515: the connected screens keep focus, name themselves, count what waits and speak in words (MC-511 U3, U4, U7, U10, U17, U18).
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, test } from 'vitest'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { computerTime } from '../src/Bots'
import { content } from '../src/Dashboard'
import { Desk } from '../src/desk'
import { language, t, w } from '../src/i18n'
import { label } from '../src/protocol'
import { Shell } from '../src/Shell'
import { mac, machines, openDesk } from './render'

afterEach(cleanup)
const cmd = z.object({ actionId: z.uuidv4(), input: z.unknown() })
const at = '2026-12-16T10:00:00Z'

test('the menu counts what waits on the person and says it in the item’s name', async () => {
  await openDesk((_, __, path) => {
    if (path === '/m1/state') return fixture.state
    throw Error('unexpected read ' + path)
  })
  // The fixture's first window asks one question.
  const name = w('inbox') + ', ' + w('inboxCount', { count: '1' })
  const inbox = screen.getByRole('button', { name })
  expect(inbox.querySelector('.navCount')?.textContent).toBe('1')
  expect(screen.getByRole('heading', { level: 1 }).textContent).toBe(t('sidebar.workspacesHeader') + ' · ' + label(mac))
  expect(document.title).toBe([t('sidebar.workspacesHeader'), label(mac), 'Mighty Code', w('web')].join(' · '))
  fireEvent.click(inbox)
  expect(document.title.startsWith(w('inbox') + ' · ')).toBe(true)
})

test('the admin button keeps its name when its label hides', () => {
  const desk = new Desk(async () => {
    throw new Error('no computer')
  })
  render(<Shell desk={desk} computers={machines} start={null} content={content} manage={() => null} />)
  const button = screen.getByRole('button', { name: w('manage') })
  expect(button.getAttribute('title')).toBe(w('manage'))
})

const detail = { protocol: 1, revision: 1, session: fixture.state.sessions[0], entries: [], queued: [], permissions: [] }
test('opening an inbox request moves focus into it, and Back returns focus to its row', async () => {
  const { user } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/bots') return { timeZone: 'UTC', paused: false, approvals: [], reports: [], bots: [] }
    if (path === '/m1/loops') return { enabled: true, loops: [] }
    if (path === '/m1/sessions/s1') return detail
    throw Error('unexpected read ' + path)
  })
  await user.click(screen.getByText(w('inbox')))
  const row = screen.getByText('Review').closest('button')!
  await user.click(row)
  expect(row.getAttribute('aria-current')).toBe('true')
  expect(document.activeElement?.getAttribute('role')).toBe('region')
  expect(document.activeElement?.classList.contains('detail')).toBe(true)
  await user.click(screen.getByRole('button', { name: w('goBack') }))
  expect(document.activeElement).toBe(row)
})

test('sending keeps focus in the composer, which only reads until the computer answers', async () => {
  const reply = Promise.withResolvers<unknown>()
  const { user } = await openDesk((_, method, path) => {
    if (method === 'POST') return reply.promise
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/sessions/s1') return detail
    throw Error('unexpected read ' + path)
  })
  await user.click(screen.getByText('Review'))
  const field = await screen.findByRole<HTMLTextAreaElement>('textbox')
  await user.type(field, 'next step')
  await user.click(screen.getByRole('button', { name: w('enqueue') }))
  expect(field.readOnly).toBe(true)
  expect(field.disabled).toBe(false)
  expect(document.activeElement).toBe(field)
  await act(async () => reply.resolve({ accepted: 'queued' }))
  await screen.findByText(w('taskQueued'))
  expect(field.readOnly).toBe(false)
  expect(document.activeElement).toBe(field)
  expect(screen.getByRole('log', { name: w('chatView') })).toBeTruthy()
})

const loop = {
  id: 'loop',
  paneId: 's1',
  title: 'Sync',
  goal: 'Check sync',
  workspaceId: 'w1',
  workspace: 'Atlas',
  state: 'running',
  phase: 'verify',
  costUsd: 0.3,
  limits: { maxIterations: 10, maxCostUsd: 5, maxMinutes: 360 },
  criteria: [{ id: 'c1', text: 'App checks', status: 'pending', level: 'L2' }],
  iterations: [{ runId: 'run', n: 1, outcome: 'failed', startedAt: at, failed: ['c1'], changedFiles: 1, added: 1, removed: 0 }],
}
const rounds = {
  rounds: {
    run: {
      runId: 'run',
      asked: 'go',
      said: [],
      plan: [{ text: 'Write the parser', status: 'in_progress' }],
      answer: 'Done',
      files: [{ path: 'src/main.ts', status: 'M', added: 1, removed: 0 }],
      more: 0,
      checks: [],
      live: false,
    },
  },
}
async function loops() {
  const posts: unknown[] = []
  const opened = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      posts.push([path, cmd.parse(body).input])
      return loop
    }
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/loops') return { enabled: true, loops: [loop] }
    if (path === '/m1/loops/loop/rounds') return rounds
    throw Error('unexpected read ' + path)
  })
  await opened.user.click(screen.getByText(t('loop.ui.tab')))
  await opened.user.click(await screen.findByText('Sync'))
  await screen.findByText('Done')
  return { ...opened, posts }
}

test('a loop’s plan steps and changed files say their state in words', async () => {
  await loops()
  expect(screen.getByText('Write the parser · ' + w('stepActive'))).toBeTruthy()
  expect(screen.getByText(/src\/main\.ts/).textContent).toContain(w('fileModified'))
  expect(document.body.textContent).not.toContain('in_progress')
})

test('stopping a loop asks with Cancel focused; Escape closes and returns focus to Stop', async () => {
  const { user, posts } = await loops()
  const stop = screen.getByRole('button', { name: t('loop.ui.action.stop') })
  await user.click(stop)
  const group = screen.getByRole('group', { name: t('phone.loops.stopConfirmTitle') })
  expect(document.activeElement).toBe(within(group).getByRole('button', { name: w('cancel') }))
  await user.keyboard('{Escape}')
  expect(screen.queryByRole('group', { name: t('phone.loops.stopConfirmTitle') })).toBeNull()
  expect(document.activeElement).toBe(stop)
  expect(posts).toEqual([])
})

test('the loop note counts characters, not bytes', async () => {
  const { user } = await loops()
  await user.type(screen.getByLabelText(w('loopNote')), '한글 메모')
  expect(screen.getByText(w('chars', { count: '5' }))).toBeTruthy()
})

test('a computer time is shown in the computer’s zone, not the browser’s', () => {
  const zone = 'Pacific/Kiritimati'
  const expected = new Intl.DateTimeFormat(language, { dateStyle: 'short', timeStyle: 'short', timeZone: zone }).format(new Date(at))
  expect(computerTime(at, zone)).toBe(expected)
  expect(computerTime(at, 'UTC')).not.toBe(expected)
  // An unknown zone falls back to the browser's rather than failing.
  expect(computerTime(at, 'Not/AZone')).toBeTruthy()
  expect(computerTime(null, zone)).toBe('—')
})

const bot = {
  id: 's1',
  handle: '봄',
  kind: 'independent',
  state: 'idle',
  asleep: false,
  schedules: [{ key: 'w:app:s:daily', name: 'daily', enabled: true, own: true, runnable: true, next: at }],
}
test('a bot’s confirmation takes focus, Escape returns it, and the next run uses the computer’s zone', async () => {
  const posts: unknown[] = []
  const { user } = await openDesk((_, method, path) => {
    if (method === 'POST') posts.push(path)
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/bots')
      return {
        timeZone: 'Pacific/Kiritimati',
        paused: false,
        bots: [bot],
        approvals: [],
        reports: [
          { id: 'r', handle: '봄', pane: 's1', at, status: 'ok', summary: 'fine', items: [], run: { id: 'run-1', name: 'daily', at, state: 'done' } },
        ],
      }
    throw Error('unexpected read ' + path)
  })
  await user.click(screen.getByText(t('phone.tabs.bots')))
  await user.click(await screen.findByText('@봄'))
  expect(document.activeElement?.getAttribute('role')).toBe('region')
  expect(screen.getByText(w('next')).nextElementSibling?.textContent).toBe(computerTime(at, 'Pacific/Kiritimati'))
  expect(screen.getByText(new RegExp(w('original') + ' · daily')).textContent).toContain(w('completed'))
  const run = screen.getByRole('button', { name: w('runNow') })
  await waitFor(() => expect(run.matches(':disabled')).toBe(false))
  await user.click(run)
  expect(document.activeElement?.textContent).toBe(w('cancel'))
  await user.keyboard('{Escape}')
  expect(document.activeElement).toBe(run)
  expect(posts).toEqual([])
})

test('plan feedback counts characters and says why approving is off', async () => {
  const { user } = await openDesk(
    (_, __, path) => {
      if (path === '/m1/state') return fixture.state
      if (path === '/m1/bots') return { timeZone: 'UTC', paused: false, approvals: [], reports: [], bots: [] }
      if (path === '/m1/loops') return { enabled: true, loops: [] }
      if (path === '/m1/sessions/s1')
        return {
          ...detail,
          permissions: [{ id: 'plan', runId: 's1', toolName: 'Plan', title: 'Plan', summary: '', plan: 'Do it', fields: [], canAllow: false }],
        }
      throw Error('unexpected read ' + path)
    },
  )
  await user.click(screen.getByText(w('inbox')))
  await user.click(screen.getByText('Review'))
  const approve = await screen.findByText(t('plan.card.approveConfirm'))
  expect(screen.queryByText(w('planFeedbackHint', { revise: t('plan.card.revise') }))).toBeNull()
  await user.type(screen.getByLabelText(w('giveFeedback')), '두 단계로')
  expect(approve.matches(':disabled')).toBe(true)
  expect(screen.getByText(w('planFeedbackHint', { revise: t('plan.card.revise') }))).toBeTruthy()
  expect(screen.getByText(w('chars', { count: '5' }))).toBeTruthy()
})
