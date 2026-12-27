// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { act, cleanup, screen, waitFor, within } from '@testing-library/react'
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

const listing = () => within(screen.getByRole('complementary', { name: w('inbox') }))
const sidebarInbox = () => screen.getByTestId('sidebar-inbox')
const approval = {
  id: 'job', handle: 'reviewer', paneId: 's1', rule: 'Review', type: 'pr', subject: 'PR 14',
  at: '2026-12-16T01:00:00Z', what: 'Run review',
}

test('the sidebar and inbox count a mixed pane once and keep computer-only steps, bot approvals and results separate', async () => {
  const session = { ...details.session!, pendingQuestions: 2, pendingPermissions: 2, computerPermissions: 1, hostOnly: true }
  const activity = {
    ...bots,
    approvals: [approval],
    bots: [{ id: 's1', handle: 'reviewer', kind: 'workspace', state: 'needsYou', asleep: false, schedules: [] }],
  }
  const { user } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return { ...fixture.state, sessions: [session, ...fixture.state.sessions.slice(1)] }
    if (path === '/m1/bots') return activity
    if (path === '/m1/loops') return loops
    throw Error('a summary should not fetch any pane')
  })
  const summary = t('myWork.summary', { windows: '1', requests: '3' })
  const kinds = t('myWork.questions', { count: '2' }) + ' · ' + t('myWork.permissions', { count: '1' })
  const computer = t('myWork.computer', { count: '2' })
  const jobs = t('myWork.bots', { count: '1' })
  const inbox = sidebarInbox()
  await waitFor(() => expect(inbox.getAttribute('aria-description')).toBe([summary, kinds, computer, jobs].join(' · ')))
  expect(inbox.querySelector('.sidebar-review-count')?.textContent).toBe('3')
  await user.click(inbox)
  const list = listing()
  expect(list.getByRole('heading', { name: t('myWork.title') })).toBeTruthy()
  expect(list.getByRole('status').textContent).toContain(summary)
  expect(list.getByRole('status').textContent).toContain(computer)
  const row = list.getByText('Review').closest('button')!
  expect(row.textContent).toContain(kinds)
  expect(row.textContent).toContain(computer)
  expect(list.getByRole('heading', { name: jobs })).toBeTruthy()
  expect(list.getByText('PR 14')).toBeTruthy()
  expect(list.getByRole('heading', { name: t('myWork.results', { count: '2' }) })).toBeTruthy()
  expect(list.getAllByRole('button').filter((button) => button.classList.contains('item'))).toHaveLength(4)
})

test('background activity and a bot attention dot alone do not ask for an answer', async () => {
  const activity = { ...details.session!, pendingQuestions: 0, pendingPermissions: 0, waiting: { total: 4 } }
  const bot = { id: activity.id, handle: 'reviewer', kind: 'workspace', state: 'needsYou', asleep: false, schedules: [] }
  const { user } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return { ...fixture.state, sessions: [activity, fixture.state.sessions[2]] }
    if (path === '/m1/bots') return { ...bots, bots: [bot] }
    if (path === '/m1/loops') return loops
    throw Error('a summary should not fetch any pane')
  })
  await user.click(sidebarInbox())
  const list = listing()
  await list.findByText(t('myWork.empty'))
  expect(sidebarInbox().querySelector('.sidebar-review-count')).toBeNull()
  expect(sidebarInbox().getAttribute('aria-description')).toBeNull()
  expect(list.queryByText(activity.title)).toBeNull()
  expect(list.getByRole('heading', { name: t('myWork.results', { count: '1' }) })).toBeTruthy()
  expect(list.getByText('Build')).toBeTruthy()
})

test('a reader is sent to the computer for each decision, with no response badge or run controls', async () => {
  const session = { ...details.session!, pendingQuestions: 2, pendingPermissions: 2, computerPermissions: 1, hostOnly: true }
  const { user } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return { ...fixture.state, sessions: [session] }
    if (path === '/m1/bots') return { ...bots, approvals: [approval] }
    if (path === '/m1/loops') return loops
    if (path === '/m1/sessions/s1') return { ...details, session, permissions: [request] }
    throw Error('unexpected read')
  }, { read: true, execute: false, respond: false })
  expect(sidebarInbox().querySelector('.sidebar-review-count')).toBeNull()
  await user.click(sidebarInbox())
  expect(listing().getByRole('status').textContent).toBe(t('myWork.computer', { count: '5' }))
  expect(listing().queryByText(w('approveRun'))).toBeNull()
  await user.click(await inboxRow('Review'))
  await screen.findByText(request.title)
  expect(screen.queryByText(t('permission.allowOnce'))).toBeNull()
  await user.click(await inboxRow('PR 14'))
  expect(screen.queryByRole('button', { name: w('approveRun') })).toBeNull()
  expect(screen.queryByRole('button', { name: w('skipJob') })).toBeNull()
})

test('answering one card elsewhere updates both counts without putting a new decision under the pointer', async () => {
  const question = (id: string) => ({
    ...request, id, title: id, canAllow: false,
    questionnaire: { questions: [{ question: id + '?', header: id, multiSelect: false, options: [] }] },
  })
  const a = question('Location')
  const b = question('Time')
  let permissions = [a, b, request]
  const session = () => ({
    ...details.session!, pendingQuestions: permissions.length - 1, pendingPermissions: 1, revision: 4 - permissions.length,
  })
  const posts: string[] = []
  const { desk, user } = await openDesk((_, method, path) => {
    if (method === 'POST') posts.push(path)
    if (path === '/m1/state') return { ...fixture.state, revision: session().revision, sessions: [session()] }
    if (path === '/m1/bots') return bots
    if (path === '/m1/loops') return loops
    if (path === '/m1/sessions/s1') return { ...details, session: session(), permissions }
    throw Error('unexpected request')
  })
  await user.click(sidebarInbox())
  await user.click(await inboxRow('Review'))
  await user.click(await screen.findByText('Location'))
  expect(screen.getByText(t('phone.questionnaire.cancel'))).toBeTruthy()
  expect(sidebarInbox().querySelector('.sidebar-review-count')?.textContent).toBe('3')
  permissions = [b, request]
  await act(() => desk.refresh(false))
  await screen.findByText(w('settled'))
  expect(screen.queryByText(t('phone.questionnaire.cancel'))).toBeNull()
  expect(listing().getByRole('status').textContent).toBe(t('myWork.summary', { windows: '1', requests: '2' }))
  expect(sidebarInbox().querySelector('.sidebar-review-count')?.textContent).toBe('2')
  await user.click(screen.getByText('Time'))
  permissions = [request]
  await act(() => desk.refresh(false))
  await screen.findByText(w('settled'))
  expect(screen.queryByText(t('permission.allowOnce'))).toBeNull()
  expect(sidebarInbox().querySelector('.sidebar-review-count')?.textContent).toBe('1')
  await user.click(screen.getByText(request.title))
  expect(screen.getByText(t('permission.allowOnce'))).toBeTruthy()
  expect(posts).toEqual([])
})

test('a lost answer stays locked when the user leaves and reopens the same card', async () => {
  const { posts, user } = await setup({}, true, new Failure('timeout'))
  await user.click(screen.getByText(t('permission.deny')))
  await screen.findByRole('alert')
  await user.click(screen.getByRole('button', { name: w('goBack') }))
  await user.click(await inboxRow('Review'))
  const allow = await screen.findByText(t('permission.allowOnce'))
  expect(allow.matches(':disabled')).toBe(true)
  await user.click(allow)
  expect(posts).toEqual([[mac.serverId, permission, { ...ids, allow: false }]])
})

test('the only remaining request is not auto-opened when a list of choices shrinks', async () => {
  let choices = [request, { ...request, id: 'other', title: 'Second approval' }]
  const { user, desk } = await openDesk((_, __, path) => {
    const session = { ...details.session!, pendingPermissions: choices.length, pendingQuestions: 0, revision: 3 - choices.length }
    if (path === '/m1/state') return { ...fixture.state, revision: session.revision, sessions: [session] }
    if (path === '/m1/sessions/s1') return { ...details, session, permissions: choices }
    if (path === '/m1/bots') return bots
    if (path === '/m1/loops') return loops
    throw Error('unexpected request')
  })
  await user.click(sidebarInbox())
  await user.click(await inboxRow('Review'))
  await screen.findByRole('button', { name: /Second approval/ })
  choices = [request]
  await act(() => desk.refresh(false))
  await waitFor(() => expect(screen.queryByText('Second approval')).toBeNull())
  expect(screen.queryByText(t('permission.allowOnce'))).toBeNull()
  await user.click(screen.getByText(request.title))
  expect(screen.getByText(t('permission.allowOnce'))).toBeTruthy()
})

test.each([true, false])('a conversation only offers the first request this browser can answer (respond=%s)', async (respond) => {
  const session = { ...details.session!, pendingQuestions: 0, pendingPermissions: 2, computerPermissions: 1, hostOnly: true }
  const app = { ...request, id: 'app', title: 'Only on this computer', canAllow: false }
  const { user } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return { ...fixture.state, sessions: [session] }
    if (path === '/m1/bots') return bots
    if (path === '/m1/loops') return loops
    if (path === '/m1/sessions/s1') return { ...details, session, hostOnly: true, permissions: [app, request] }
    throw Error('unexpected read')
  }, { ...fixture.info.access, respond })
  await user.click(screen.getByText('Review'))
  await screen.findByRole('textbox')
  const panel = within(document.querySelector<HTMLElement>('.conversation')!)
  await panel.findByText(t('myWork.computer', { count: respond ? '2' : '3' }))
  expect(panel.queryByText(w('waiting') + ' · 2')).toBeNull()
  expect(panel.queryByText(w('asking') + ' · 2')).toBeNull()
  if (respond) {
    expect(panel.getByText(request.title)).toBeTruthy()
    expect(panel.getByText(t('myWork.permissions', { count: '1' }))).toBeTruthy()
    await user.click(panel.getByText(w('viewRequest')))
    await screen.findByText(t('permission.allowOnce'))
  } else {
    expect(panel.queryByText(w('viewRequest'))).toBeNull()
    expect(panel.queryByText(request.title)).toBeNull()
  }
})

test('a new run reusing the request ID cannot replace the card opened from a conversation', async () => {
  let revision = 1
  const { user, desk } = await openDesk((_, __, path) => {
    const session = { ...details.session!, pendingPermissions: 1, pendingQuestions: 0, revision }
    if (path === '/m1/state') return { ...fixture.state, revision, sessions: [session] }
    if (path === '/m1/sessions/s1') return {
      ...details, session, permissions: [{ ...request, title: 'Request ' + revision, runId: 'run-' + revision }],
    }
    if (path === '/m1/bots') return bots
    if (path === '/m1/loops') return loops
    throw Error('unexpected request')
  })
  await user.click(screen.getByText('Review'))
  await user.click(await screen.findByText(w('viewRequest')))
  await screen.findByText(t('permission.allowOnce'))
  revision++
  await act(() => desk.refresh(false))
  await screen.findByText(w('settled'))
  expect(screen.queryByText(t('permission.allowOnce'))).toBeNull()
  await user.click(screen.getByText('Request 2'))
  expect(screen.getByText(t('permission.allowOnce'))).toBeTruthy()
})
