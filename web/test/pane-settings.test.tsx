// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen, within } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { w } from '../src/i18n'
import { Failure } from '../src/protocol'
import { openDesk } from './render'

afterEach(cleanup)

// MC-506: a browser changes a pane's model and permission mode only when the computer allows it.
const session = { ...fixture.state.sessions[0]!, status: 'idle' }
const state = { ...fixture.state, sessions: [session, ...fixture.state.sessions.slice(1)] }
const settings = {
  editable: true,
  model: 'gpt-5',
  permissionMode: 'manual',
  options: {
    models: [
      { id: 'gpt-5', label: 'GPT-5' },
      { id: 'gpt-5-mini', label: 'GPT-5 mini' },
    ],
    permissionModes: [
      { id: 'manual', label: 'Ask first' },
      { id: 'acceptEdits', label: 'Accept edits' },
    ],
  },
}
const detail = { protocol: 1, revision: session.revision, session, entries: [], permissions: [], queued: [], settings }
const grant = { read: true, execute: true, respond: true, settings: true }

function host(posts: { path: string; body: unknown }[], shown = detail) {
  return (_: unknown, method: string, path: string, body: unknown) => {
    if (method === 'POST') {
      posts.push({ path, body })
      return { ok: true }
    }
    if (path === '/m1/state') return state
    if (path === '/m1/sessions/s1') return shown
    return { ...detail, session: fixture.state.sessions[1] }
  }
}

test('without the grant the pane shows no model or permission pickers', async () => {
  const posts: { path: string; body: unknown }[] = []
  const { user } = await openDesk(host(posts), { read: true, execute: true, respond: true })
  await user.click(screen.getByText(session.title))
  await screen.findByRole('textbox')
  expect(screen.queryByRole('region', { name: w('paneSettings') })).toBeNull()
  expect(screen.queryByLabelText(w('model'))).toBeNull()
})

test('with the grant a new model and permission mode are posted to the pane', async () => {
  const posts: { path: string; body: unknown }[] = []
  const { user } = await openDesk(host(posts), grant)
  await user.click(screen.getByText(session.title))
  const group = await screen.findByRole('region', { name: w('paneSettings') })
  const model = within(group).getByLabelText(w('model'))
  await user.selectOptions(model, 'gpt-5-mini')
  await screen.findByText(w('settingsChanged'))
  await user.selectOptions(within(group).getByLabelText(w('permission')), 'acceptEdits')
  expect(posts.map((post) => [post.path, (post.body as { input: unknown }).input])).toEqual([
    ['/m1/sessions/s1/settings', { model: 'gpt-5-mini' }],
    ['/m1/sessions/s1/settings', { permissionMode: 'acceptEdits' }],
  ])
})

test('a running pane keeps its pickers shut and says why', async () => {
  const posts: { path: string; body: unknown }[] = []
  const running = { ...session, status: 'running' }
  const locked = { ...detail, session: running, settings: { ...settings, editable: false } }
  const { user } = await openDesk((h, method, path, body) => {
    if (path === '/m1/state') return { ...state, sessions: [running, ...fixture.state.sessions.slice(1)] }
    return host(posts, locked)(h, method, path, body)
  }, grant)
  await user.click(screen.getByText(session.title))
  const group = await screen.findByRole('region', { name: w('paneSettings') })
  const permission = within(group).getByLabelText(w('permission')) as HTMLSelectElement
  expect(permission.disabled).toBe(true)
  expect(within(group).getByText(w('settingsWhileRunning'))).toBeTruthy()
  expect(posts).toEqual([])
})

test('an idle pane in full access keeps its pickers shut even when the host marks it editable', async () => {
  const posts: { path: string; body: unknown }[] = []
  const full = { ...detail, settings: { ...settings, editable: true, permissionMode: 'fullAccess' } }
  const { user } = await openDesk(host(posts, full), grant)
  await user.click(screen.getByText(session.title))
  const group = await screen.findByRole('region', { name: w('paneSettings') })
  const permission = within(group).getByLabelText(w('permission')) as HTMLSelectElement
  const model = within(group).getByLabelText(w('model')) as HTMLSelectElement
  expect(permission.disabled).toBe(true)
  expect(model.disabled).toBe(true)
  expect(permission.selectedOptions[0]?.textContent).toBe(w('fullAccessDesktop'))
  expect(within(group).queryByText(w('settingsWhileRunning'))).toBeNull()
  expect(posts).toEqual([])
})

test('a pane that started working before the view caught up says to wait, not that it is gone', async () => {
  const posts: { path: string; body: unknown }[] = []
  const refusing = (h: unknown, method: string, path: string, body: unknown) => {
    if (method === 'POST') {
      posts.push({ path, body })
      throw new Failure('gone', 409)
    }
    return host(posts)(h, method, path, body)
  }
  const { user } = await openDesk(refusing, grant)
  await user.click(screen.getByText(session.title))
  const group = await screen.findByRole('region', { name: w('paneSettings') })
  await user.selectOptions(within(group).getByLabelText(w('model')), 'gpt-5-mini')
  expect(await within(group).findByRole('alert')).toHaveProperty('textContent', w('settingsWhileRunning'))
  expect(within(group).queryByText(w('gone'))).toBeNull()
  expect(posts).toHaveLength(1)
})
