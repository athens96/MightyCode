// @vitest-environment jsdom
// MC-524: what the web's own box guaranteed, held by the app's input box.
import { afterEach, expect, test } from 'vitest'
import { cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { t, w } from '../src/i18n'
import { deskWords, editor, mac, openDesk, primary } from './render'

afterEach(cleanup)
const session = { ...fixture.state.sessions[0]!, status: 'idle' }
const at = session.updatedAt
const asked = (id: string, text: string) => ({ id, kind: 'user', text, timestamp: at })
async function open(over: object = {}) {
  const posts: unknown[] = []
  const opened = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      posts.push([path, (body as { input: unknown }).input])
      return { accepted: 'started' }
    }
    if (path === '/m1/state') return { ...fixture.state, sessions: [session] }
    if (path === '/m1/sessions/s1') return { protocol: 1, revision: 1, session, entries: [], permissions: [], queued: [], ...over }
    throw Error('unexpected read ' + path)
  })
  await opened.user.click(screen.getByText(session.title))
  return { ...opened, posts, field: await editor() }
}

test('Enter sends once, Shift+Enter and an input method’s Enter do not', async () => {
  const { user, posts, field } = await open()
  await user.type(field, 'one{Shift>}{Enter}{/Shift}two')
  expect(field.value).toBe('one\ntwo')
  fireEvent.keyDown(field, { key: 'Enter', isComposing: true })
  fireEvent.keyDown(field, { key: 'Enter', keyCode: 229 })
  expect(posts).toEqual([])
  await user.keyboard('{Enter}{Enter}')
  await waitFor(() => expect(field.value).toBe(''))
  expect(posts).toEqual([['/m1/sessions/s1/submit', { text: 'one\ntwo' }]])
})

test('words over 32 KB are not sent and say so', async () => {
  const { user, posts, field } = await open()
  fireEvent.input(field, { target: { value: '가'.repeat(10923) } })
  expect(screen.getByRole('alert').textContent).toBe(w('tooLong'))
  expect(primary().disabled).toBe(true)
  await user.click(field)
  await user.keyboard('{Enter}')
  expect(posts).toEqual([])
  expect(field.value).toHaveLength(10923)
  fireEvent.input(field, { target: { value: '가'.repeat(10922) } })
  expect(screen.queryByRole('alert')).toBeNull()
  expect(primary().disabled).toBe(false)
})

test('the arrows bring back the pane’s earlier requests and the words being typed', async () => {
  const { user, field, desk } = await open({ entries: [asked('a', 'first request'), asked('b', 'second request')] })
  await user.type(field, 'draft')
  await user.keyboard('{ArrowUp}')
  expect(field.value).toBe('second request')
  await user.keyboard('{Home}{ArrowUp}')
  expect(field.value).toBe('first request')
  await user.keyboard('{ArrowDown}{ArrowDown}')
  expect(field.value).toBe('draft')
  // Kept at once, before typing rests.
  await user.type(field, '!')
  expect(desk.drafts.get(mac.serverId + ' /m1/sessions/s1/submit')?.text).toBe('draft!')
})

test('what only the computer does is not in the box', async () => {
  const { user, field } = await open({ composer: { model: 'Opus', permission: 'Plan', unlocked: false, showsEffort: false, effort: '', showsFast: false, fast: false } })
  const box = within(screen.getByTestId('composer'))
  for (const key of ['composer.attach.name', 'integrations.open', 'composer.more', 'composer.statusLine.name', 'queue.worktree'])
    expect(box.queryByRole('button', { name: deskWords(key) }), key).toBeNull()
  for (const id of ['composer-computer', 'composer-worktree', 'composer-busy-send']) expect(box.queryByTestId(id), id).toBeNull()
  await user.type(field, '/')
  expect(screen.queryByTestId('slash-palette')).toBeNull()
  await user.clear(field)
  await user.type(field, '@')
  expect(screen.queryByTestId('workspace-mention-palette')).toBeNull()
  fireEvent.contextMenu(primary())
  expect(screen.queryByRole('menu')).toBeNull()
})

test('a bot opened before a reconnect has its row in the tab shown', async () => {
  const { desk } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/bots') return { timeZone: 'UTC', paused: false, approvals: [], reports: [], bots: [{ id: 's1', kind: 'independent', handle: 'spring', state: 'idle', asleep: false, schedules: [] }] }
    throw Error('unexpected read ' + path)
  })
  desk.disconnect()
  desk.routes.set(mac.serverId, { section: 'bots', id: 's1' })
  await desk.select(mac)
  await waitFor(() => expect(screen.getByTestId('sidebar-tab-bots').getAttribute('aria-selected')).toBe('true'))
  expect(screen.getByText(t('phone.tabs.bots'))).toBeTruthy()
})
