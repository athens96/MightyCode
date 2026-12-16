// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen, waitFor } from '@testing-library/react'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { openDesk } from './render'
import { t, w } from '../src/i18n'
import { loop, loopReason } from '../src/loopData'

const limits = { maxIterations: 10, maxCostUsd: 5, maxMinutes: 360 }
const draft = {
  id: 'draft-1',
  goal: 'Check sync',
  workspaceId: 'w1',
  limits,
  criteria: [
    { id: 'c1', text: 'App checks', status: 'pending', level: 'L2' },
    { id: 'c2', text: 'Type checks', status: 'pending', level: 'L1' },
  ],
}
const startedAt = '2026-12-16T06:00:00Z'
const running = {
  ...draft,
  id: 'loop',
  paneId: 's1',
  title: 'Sync',
  state: 'running',
  phase: 'verify',
  costUsd: 0.3,
  workspace: 'Atlas',
  iterations: [
    { runId: 'run', n: 1, outcome: 'failed', startedAt, failed: ['c1'], changedFiles: 1, added: 10, removed: 1 },
  ],
}
const rounds = {
  rounds: {
    run: {
      runId: 'run',
      asked: 'verify locally',
      said: [{ text: 'Analyzed' }],
      plan: [],
      answer: 'Found a problem',
      files: [{ path: 'src/main.ts', status: 'M' }],
      more: 0,
      checks: [{ id: 'c1', passed: false, summary: '2 tests failed', durationMs: 30 }],
      live: false,
    },
  },
}
afterEach(cleanup)
async function setup(options: { enabled?: boolean; readonly?: boolean; empty?: boolean } = {}) {
  const posts: unknown[] = []
  let rows = options.empty ? [] : [running]
  const { user } = await openDesk(
    (_, method, path, body) => {
      if (method === 'POST') {
        const { input } = z.object({ actionId: z.uuidv4(), input: z.unknown() }).parse(body)
        posts.push([path, input])
        if (path === '/m1/loops/draft') return draft
        const state = path.endsWith('/stop') ? 'stopped' : path.endsWith('/pause') ? 'paused' : 'running'
        rows = [{ ...running, state }]
        return rows[0]
      }
      if (path.endsWith('/state')) return { ...fixture.state, loopsRevision: posts.length }
      if (path === '/m1/loops') return { enabled: options.enabled ?? true, loops: rows }
      if (path === '/m1/loops/loop/rounds') return rounds
      throw Error('Unexpected request')
    },
    { ...fixture.info.access, execute: !options.readonly },
  )
  await user.click(screen.getByText(t('loop.ui.tab')))
  return { user, posts }
}
test('a reviewed loop starts once with chosen ids and reduced limits', async () => {
  const { user, posts } = await setup({ empty: true })
  await user.click(await screen.findByText(w('newLoop')))
  const button = screen.getByRole('button', { name: w('draft') })
  expect(button.matches(':disabled')).toBe(true)
  await user.type(screen.getByLabelText(t('loop.ui.create.goal')), draft.goal)
  await user.click(button)
  const start = await screen.findByText(t('loop.ui.startButton'))
  const count = screen.getByRole('spinbutton', { name: /Max iterations/ })
  await user.clear(count)
  await user.type(count, '11')
  expect(start.matches(':disabled')).toBe(true)
  expect(screen.getByText(w('loopLimitError'))).toBeTruthy()
  await user.clear(count)
  await user.type(count, '3')
  await user.click(screen.getByRole('checkbox', { name: /App checks/ }))
  expect(start.matches(':disabled')).toBe(true)
  await user.click(screen.getByRole('checkbox', { name: /Type checks/ }))
  await user.dblClick(start)
  await screen.findByText('Found a problem')
  expect(posts).toEqual([
    ['/m1/loops/draft', { workspaceId: 'w1', goal: draft.goal }],
    [
      '/m1/loops/start',
      {
        workspaceId: 'w1',
        goal: draft.goal,
        draftId: draft.id,
        agent: 'claude',
        criteria: ['c2'],
        limits: { ...limits, maxIterations: 3 },
      },
    ],
  ])
})
test('turns stay connected to checks and files, stop requires confirmation and removes all controls', async () => {
  const { user, posts } = await setup()
  await user.click(await screen.findByText('Sync'))
  await screen.findByText('2 tests failed')
  expect(screen.getByText(/src\/main.ts/)).toBeTruthy()
  await user.type(screen.getByLabelText(w('loopNote')), 'Fix the parser')
  await user.click(screen.getByText(t('loop.ui.notes.send')))
  const click = async (verb: string) => {
    const button = await screen.findByText(t('loop.ui.action.' + verb))
    await waitFor(() => expect(button.matches(':disabled')).toBe(false))
    await user.click(button)
  }
  await click('pause')
  await click('resume')
  await click('stop')
  expect(posts).toHaveLength(3)
  await user.click(screen.getByText(w('confirm')))
  await waitFor(() => expect(screen.queryByLabelText(w('loopNote'))).toBeNull())
  expect(screen.queryByText(t('loop.ui.action.resume'))).toBeNull()
  expect(posts).toEqual(
    ['note', 'pause', 'resume', 'stop'].map((key) => [
      '/m1/loops/loop/' + key,
      key === 'note' ? { text: 'Fix the parser' } : {},
    ]),
  )
})
test('the feature switch hides the list and disables creation', async () => {
  const { posts } = await setup({ enabled: false })
  await screen.findByText(t('phone.loops.disabled'))
  expect(screen.queryByText('Sync')).toBeNull()
  expect(screen.queryByText(w('newLoop'))).toBeNull()
  expect(posts).toHaveLength(0)
})
test('readers can see results but cannot start or control work', async () => {
  const { user, posts } = await setup({ readonly: true })
  await user.click(await screen.findByText('Sync'))
  await screen.findByText('2 tests failed')
  expect(screen.getByText(w('newLoop')).matches(':disabled')).toBe(true)
  expect(screen.getByText(t('loop.ui.action.stop')).matches(':disabled')).toBe(true)
  expect(posts).toHaveLength(0)
})
test('the host decides the reason a loop finished', () => {
  for (const stopReason of ['passed', 'maxIterations', 'sameFailure', 'person']) {
    const item = loop.parse({ ...running, state: 'failed', stopReason })
    expect(loopReason(item)).toBe(t('loop.ui.stop.' + stopReason))
  }
})
