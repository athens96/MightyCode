// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { act, cleanup, screen, waitFor } from '@testing-library/react'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { label, Failure } from '../src/protocol'
import { inboxRow, mac, openDesk, pc } from './render'
import { t, w } from '../src/i18n'

const request = {
  id: 'approval-a',
  runId: 's1',
  toolName: 'Build',
  title: 'Run task',
  summary: 'Build current branch',
  fields: [{ label: 'Task', value: 'npm run build' }],
  canAllow: true,
}
const bots = { timeZone: 'UTC', paused: false, approvals: [], reports: [], bots: [] }
const loops = { enabled: true, loops: [] }
const details = { protocol: 1, revision: 1, session: fixture.state.sessions[0], entries: [], queued: [] }
const cmd = z.object({ actionId: z.uuidv4(), input: z.unknown() })
afterEach(cleanup)

async function setup(extra: object = {}, respond = true, refusal?: Failure) {
  const posts: unknown[] = []
  const opened = await openDesk(
    (host, method, path, body) => {
      if (method === 'POST') {
        posts.push([host.serverId, path, cmd.parse(body).input])
        if (refusal) throw refusal
        return { ok: true }
      }
      if (path === '/m1/state') return fixture.state
      if (path === '/m1/bots') return bots
      if (path === '/m1/loops') return loops
      if (path === '/m1/sessions/s1') return { ...details, permissions: [{ ...request, ...extra }] }
      throw Error('unexpected read')
    },
    { read: true, execute: false, respond },
  )
  await opened.user.click(screen.getByText(w('inbox')))
  await opened.user.click(await inboxRow('Review'))
  await screen.findByText('Run task')
  return { ...opened, posts }
}
const permission = '/m1/sessions/s1/permission'
const ids = { requestId: request.id, runId: request.runId }
test('a responder sees the target and effect before a one-time permission and does not submit twice', async () => {
  const { user, posts } = await setup()
  expect(screen.getByText('npm run build')).toBeTruthy()
  expect(screen.getByText(label(mac) + ' · Build')).toBeTruthy()
  const button = screen.getByText(t('permission.allowOnce'))
  await user.dblClick(button)
  await screen.findByText(w('sentAnswer'))
  expect(button.matches(':disabled')).toBe(true)
  expect(posts).toEqual([[mac.serverId, permission, { ...ids, allow: true }]])
})
test('questionnaire preserves question keys and option order including custom text', async () => {
  const options = ['One', 'Two'].map((label) => ({ label, description: '' }))
  const { user, posts } = await setup({
    canAllow: false,
    questionnaire: {
      questions: [
        { question: 'Where?', header: 'Place', multiSelect: true, options },
        { question: 'What?', header: 'Other', multiSelect: false, options: [] },
      ],
    },
  })
  const button = screen.getByText(t('phone.questionnaire.submit'))
  await user.click(screen.getByText('Two'))
  await user.click(screen.getByText('One'))
  expect(button.matches(':disabled')).toBe(true)
  await user.type(screen.getByLabelText(t('phone.questionnaire.customLabel', { header: 'Other' })), '  My answer ')
  await user.click(button)
  expect(posts).toEqual([
    [
      mac.serverId,
      '/m1/sessions/s1/answers',
      {
        ...ids,
        answers: {
          'Where?': { selectedOptions: ['One', 'Two'] },
          'What?': { selectedOptions: [], customText: 'My answer' },
        },
      },
    ],
  ])
})
test('plans allow feedback or individual confirmation, never blanket access', async () => {
  const { user, posts } = await setup({ plan: 'A change to review', canAllow: false })
  expect(screen.queryByText(t('permission.allowOnce'))).toBeNull()
  const revise = screen.getByText(t('plan.card.revise'))
  expect(revise.matches(':disabled')).toBe(true)
  await user.type(screen.getByLabelText(w('giveFeedback'), { exact: false }), 'Explain the last step')
  expect(screen.getByText(t('plan.card.approveConfirm')).matches(':disabled')).toBe(true)
  await user.click(revise)
  expect(posts).toEqual([
    [mac.serverId, '/m1/sessions/s1/plan', { ...ids, decision: 'revise', feedback: 'Explain the last step' }],
  ])
})
test('the computer answered first, so reopening the stale card cannot resubmit in place', async () => {
  const { user, posts } = await setup({}, true, new Failure('gone', 409))
  await user.click(screen.getByText(t('permission.deny')))
  await screen.findByText(w('gone'))
  await user.click(screen.getByText(t('permission.allowOnce')))
  expect(posts).toEqual([[mac.serverId, permission, { ...ids, allow: false }]])
})
test('cancelling a plan or a question refuses it', async () => {
  const plan = await setup({ plan: 'A change to review', canAllow: false })
  await plan.user.click(screen.getByText(t('plan.card.cancel')))
  expect(plan.posts).toEqual([[mac.serverId, '/m1/sessions/s1/plan', { ...ids, decision: 'cancel' }]])
  plan.unmount()
  const question = { question: 'Where?', header: 'Place', multiSelect: false, options: [] }
  const { user, posts } = await setup({ canAllow: false, questionnaire: { questions: [question] } })
  await user.click(screen.getByText(t('phone.questionnaire.cancel')))
  expect(posts).toEqual([[mac.serverId, permission, { ...ids, allow: false }]])
})
test.each([new Failure('timeout'), new Failure('denied', 403)])('an answer that may have gone, or was not allowed, cannot be sent again (%s)', async (refusal) => {
  const { user, posts } = await setup({}, true, refusal)
  await user.click(screen.getByText(t('permission.deny')))
  await screen.findByRole('alert')
  await user.click(screen.getByText(t('permission.allowOnce')))
  expect(posts).toEqual([[mac.serverId, permission, { ...ids, allow: false }]])
})
test('app-only prompts and readers cannot approve or reject', async () => {
  for (const respond of [true, false]) {
    const { posts, unmount } = await setup({ canAllow: !respond }, respond)
    expect(screen.queryByText(t('permission.allowOnce'))).toBeNull()
    expect(screen.queryByText(t('permission.deny'))).toBeNull()
    expect(screen.getByText(w('hostOnly'))).toBeTruthy()
    expect(posts).toHaveLength(0)
    unmount()
  }
})
test('a late permission from the first computer cannot replace the same pane on the second', async () => {
  const late = Promise.withResolvers<unknown>()
  const { user } = await openDesk((host, _, path) => {
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/bots') return bots
    if (path === '/m1/loops') return loops
    if (path === '/m1/sessions/s1')
      return host.serverId === mac.serverId
        ? late.promise
        : { ...details, permissions: [{ ...request, title: 'PC request' }] }
    throw Error('unexpected read')
  })
  await user.click(screen.getByText(w('inbox')))
  await user.click(await inboxRow('Review'))
  await user.selectOptions(screen.getByLabelText(w('choose')), pc.serverId)
  await user.click(await screen.findByText(w('inbox')))
  await user.click(await inboxRow('Review'))
  await screen.findByText('PC request')
  await act(async () => late.resolve({ ...details, permissions: [{ ...request, title: 'Mac request' }] }))
  await waitFor(() => expect(screen.queryByText('Mac request')).toBeNull())
  expect(screen.getByText('PC request')).toBeTruthy()
})
test('an approval uses the original bot ID and a result opens the matching conversation', async () => {
  const posts: unknown[] = []
  const at = '2026-12-16T01:00:00Z'
  const { user } = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      posts.push([path, cmd.parse(body).input])
      return { ok: true }
    }
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/bots')
      return {
        ...bots,
        approvals: [
          {
            id: 'a-5',
            handle: 'spring',
            paneId: 's1',
            rule: 'Review',
            subject: 'PR 7',
            type: 'pr',
            at,
            what: 'Check changes',
          },
        ],
      }
    if (path === '/m1/loops') return loops
    if (path === '/m1/sessions/s3')
      return {
        ...details,
        session: fixture.state.sessions[2],
        permissions: [],
        entries: [{ kind: 'assistant', text: 'Completed on this computer', id: 'final', timestamp: at }],
      }
    throw Error('unexpected read')
  })
  await user.click(screen.getByText(w('inbox')))
  await user.click(await screen.findByText('PR 7'))
  await user.click(screen.getByRole('button', { name: w('skipJob') }))
  expect(posts).toEqual([['/m1/bot-approvals/a-5/skip', {}]])
  await user.click(await inboxRow('Build'))
  await screen.findByText('Completed on this computer')
})
