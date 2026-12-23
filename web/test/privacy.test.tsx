// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { mac, pc, openDesk } from './render'
import { w, t } from '../src/i18n'
import { Shell } from '../src/Shell'
import { Desk } from '../src/desk'
import { parseInvitation } from '../src/relay'
import { relay, Failure } from '../src/protocol'

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

test('a pasted computer cannot replace a previously seen public key or disguise its name', () => {
  const make = (name: string, key: string) =>
    JSON.stringify({
      name,
      serverId: mac.serverId,
      platform: 'darwin',
      publicKey: key,
      relay,
      web: 1,
      code: 'J'.repeat(43),
    })
  expect(() => parseInvitation(make('Studio', pc.publicKey), 'Work', [mac])).toThrow('keyChanged')
  expect(() => parseInvitation(make('PC\u202Etxt', mac.publicKey), 'Work', [mac])).toThrow('invalid')
  expect(parseInvitation(make('Studio', mac.publicKey), 'Work', [mac]).host.serverId).toBe(mac.serverId)
})

test('diagnostics contain stage and reason only, never peer errors, IDs or requests', async () => {
  const log = vi.spyOn(console, 'error').mockImplementation(() => {})
  const desk = new Desk(async (_, events) => {
    events.stage?.('handshake')
    throw new Error('private contents and a token')
  })
  await desk.select(mac)
  const { container } = render(<Shell desk={desk} computers={[mac]} start={null} content={() => null} />)
  const code = container.querySelector('code')?.textContent
  expect(code).toBe('handshake / failed')
  expect(container.textContent).not.toContain('private contents')
  expect(code).not.toContain(mac.serverId)
  expect(log).not.toHaveBeenCalled()
  for (const reason of ['unsupported', 'revoked', 'timeout'] as const) {
    const failed = new Desk(async (_, e) => {
      e.pending()
      throw new Failure(reason)
    })
    await failed.select(pc)
    expect(failed.snapshot()).toMatchObject({ kind: 'error', problem: reason, stage: 'approval', reconnect: false })
  }
})
test('invalid state never leaves a readable partial workspace', async () => {
  const desk = new Desk(async () => ({
    close() {},
    async request(_, path) {
      return path === '/m1/info' ? fixture.info : { ...fixture.state, revision: 'private contents' }
    },
  }))
  await desk.select(mac)
  expect(desk.snapshot()).toMatchObject({ kind: 'error', problem: 'protocol', stage: 'state' })
  expect(desk.snapshot()).not.toHaveProperty('data')
  expect(JSON.stringify(desk.snapshot())).not.toContain('private contents')
})
test('untrusted messages, report URLs and file names stay inert and out of browser storage', async () => {
  const content = '<img src="https://outside.invalid/secret" onerror="unsafe()">'
  const file = 'test\u202Etxt.a'
  const link = 'javascript:unsafe()'
  const before = [location.href, JSON.stringify(localStorage), JSON.stringify(sessionStorage)]
  const { user, container } = await openDesk((_, __, path) => {
    if (path === '/m1/state') return fixture.state
    if (path === '/m1/bots')
      return {
        timeZone: 'UTC',
        paused: false,
        approvals: [],
        bots: [{ id: 's1', kind: 'workspace', handle: 'spring', state: 'idle', asleep: false, schedules: [] }],
        reports: [
          {
            id: 'r',
            handle: 'spring',
            pane: 's1',
            status: 'report',
            summary: content,
            at: '2026-12-16T07:00:00Z',
            items: [{ text: 'see', url: link }],
          },
        ],
      }
    if (path === '/m1/sessions/s1')
      return {
        protocol: 1,
        session: fixture.state.sessions[0],
        revision: 1,
        queued: [],
        permissions: [],
        changes: [file],
        entries: [{ id: 'e', kind: 'assistant', timestamp: '', text: content }],
      }
    throw Error('unexpected request')
  })
  await user.click(screen.getByText('Review'))
  await screen.findByText(content)
  expect(container.textContent).toContain('test\\u202Etxt.a')
  await user.click(screen.getByText(t('phone.tabs.bots')))
  await user.click(await screen.findByText('@spring'))
  const open = vi.spyOn(window, 'open').mockReturnValue(null)
  await user.click(await screen.findByRole('button', { name: 'see' }))
  expect(open).not.toHaveBeenCalled()
  expect(screen.getByText(content)).toBeTruthy()
  expect(container.querySelector('script,iframe,a[href],img[src*="outside.invalid"]')).toBeNull()
  expect([location.href, JSON.stringify(localStorage), JSON.stringify(sessionStorage)]).toEqual(before)
  await user.click(screen.getByLabelText(w('disconnect')))
  expect(container.textContent).not.toContain(content)
  open.mockRestore()
})
