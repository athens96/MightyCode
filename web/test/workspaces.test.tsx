// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { cleanup, screen, waitFor, within } from '@testing-library/react'
import { z } from 'zod'
import { deskWords, openDesk, mac, pc, primary, stop } from './render'
import { w } from '../src/i18n'
import fixture from '../../native/contracts/fixtures/web-0.9.json'

afterEach(cleanup)
const at = '2026-12-16T06:00:00Z'
const entry = { id: 'entry-2', kind: 'assistant', timestamp: at, text: '<script>bad()</script>' }
const details = {
  protocol: 1,
  revision: 1,
  session: fixture.state.sessions[0],
  entries: [entry],
  permissions: [],
  queued: [{ id: 'q', text: 'already waiting' }],
  hasOlder: true,
  changes: ['source/index.ts'],
}

test('a selected window reads earlier history, queues a message, and asks before stopping', async () => {
  const posts: unknown[] = []
  const { user, container } = await openDesk((host, method, path, body) => {
    if (method === 'POST') {
      posts.push({
        host: host.serverId,
        path,
        input: z.object({ actionId: z.uuidv4(), input: z.unknown() }).parse(body).input,
      })
      return path.endsWith('/stop') ? { stopped: true } : { accepted: 'queued' }
    }
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/sessions/s1/entries?before=entry-2&limit=50')
      return { hasMore: false, entries: [{ ...entry, id: 'earlier', text: 'older question' }] }
    if (path === '/m1/sessions/s1') return details
    throw new Error('Unexpected read')
  })
  await user.click(screen.getByText('Review'))
  expect(await screen.findByText(entry.text)).toBeTruthy()
  expect(container.querySelector('script')).toBeNull()
  expect(screen.getByText('source/index.ts')).toBeTruthy()
  expect(await screen.findByText('already waiting')).toBeTruthy()
  await user.click(screen.getByText(w('older')))
  expect(await screen.findByText('older question')).toBeTruthy()
  await user.type(screen.getByRole('textbox'), 'add this')
  await user.click(primary())
  await screen.findByText(w('taskQueued'))
  await user.click(stop())
  expect(posts).toHaveLength(1)
  await user.click(screen.getByText(w('confirm')))
  await screen.findByText(w('taskStopped'))
  expect(posts).toEqual([
    { host: mac.serverId, path: '/m1/sessions/s1/submit', input: { text: 'add this' } },
    { host: mac.serverId, path: '/m1/sessions/s1/stop', input: {} },
  ])
})
test('same names and IDs do not carry text or selection to another computer', async () => {
  const sent: unknown[] = []
  const { user } = await openDesk((host, method, path, body) => {
    if (method === 'POST') {
      sent.push([host.serverId, path, body])
      return { accepted: 'started' }
    }
    if (path.endsWith('state')) return fixture.state
    return { ...details, entries: [{ ...entry, text: host.platform }] }
  })
  await user.click(screen.getByText('Review'))
  await screen.findByText('darwin')
  await user.type(await screen.findByRole('textbox'), 'mac text')
  await user.selectOptions(screen.getByLabelText(w('choose')), pc.serverId)
  await waitFor(() => expect(screen.queryByText('darwin')).toBeNull())
  expect(screen.queryByRole('textbox')).toBeNull()
  await user.click(await screen.findByText('Review'))
  await screen.findByText('win32')
  expect(await screen.findByRole('textbox')).toHaveProperty('value', '')
  await user.type(screen.getByRole('textbox'), 'windows only')
  await user.click(primary())
  await screen.findByText(w('taskAccepted'))
  expect(sent).toEqual([
    [pc.serverId, '/m1/sessions/s1/submit', { actionId: expect.any(String), input: { text: 'windows only' } }],
  ])
})
test('new windows use an offered agent and an existing workspace ID, never a path', async () => {
  const sent: unknown[] = []
  const { user, container } = await openDesk((_, method, path, body) => {
    if (method === 'POST') {
      sent.push([path, body])
      return { sessionId: 's1' }
    }
    return path.endsWith('state') ? fixture.state : details
  })
  await user.click(screen.getByRole('button', { name: deskWords('workspace.addPaneAccessibility', { workspace: 'Atlas' }) }))
  const form = container.querySelector('form')
  if (!form) throw Error('Expected a form')
  await user.selectOptions(within(form).getByLabelText(w('agent')), 'codex')
  await user.click(within(form).getByRole('button', { name: w('newWindow') }))
  await screen.findByText('already waiting')
  expect(sent).toEqual([
    ['/m1/workspaces/w1/sessions', { actionId: expect.any(String), input: { kind: 'claude', provider: 'codex' } }],
  ])
})
test('read-only browsers can see detail but cannot start, queue or stop a task', async () => {
  const { user } = await openDesk((_, __, path) => (path.endsWith('state') ? fixture.state : details), {
    read: true,
    execute: false,
    respond: false,
  })
  expect(screen.getByRole<HTMLButtonElement>('button', { name: deskWords('workspace.addPaneAccessibility', { workspace: 'Atlas' }) }).disabled).toBe(true)
  await user.click(screen.getByText('Review'))
  await screen.findByText('already waiting')
  expect(screen.queryByRole('textbox')).toBeNull()
  expect(screen.queryByRole('button', { name: deskWords('composer.stop.name') })).toBeNull()
  expect(screen.queryByTestId('composer-primary')).toBeNull()
  expect(screen.getByText(w('lockedHelp'))).toBeTruthy()
})
