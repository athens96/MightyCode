// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { App } from '../src/App'
import { loadAccount, Unauthorized } from '../src/account'
import { t, w } from '../src/i18n'
import { Failure, relay, type Pipe } from '../src/protocol'
import { openTunnel } from '../src/relay'
import { mac } from './render'

vi.mock('../src/account', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../src/account')>()),
  loadAccount: vi.fn(),
}))
vi.mock('../src/relay', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../src/relay')>()),
  openTunnel: vi.fn(),
}))

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

const pipe: Pipe = {
  device: 'temporary-device',
  close() {},
  async request(_, path) {
    if (path === '/m1/info') return fixture.info
    if (path === '/m1/state') return fixture.state
    throw new Error('unexpected request')
  },
}

async function pair() {
  vi.mocked(loadAccount).mockRejectedValue(new Unauthorized())
  await act(async () => {
    render(<App />)
  })
  const { lastSeen: _, ...host } = mac
  const invitation = JSON.stringify({ ...host, relay, web: 1, code: 'J'.repeat(43) })
  fireEvent.change(screen.getByLabelText(w('paste')), { target: { value: invitation } })
  await act(async () => {
    fireEvent.click(screen.getByText(t('phone.pair.connect')))
  })
}

const slow: Pipe = {
  ...pipe,
  async request() {
    throw new Failure('slow')
  },
}
test.each([
  ['a slow request', 'slow', () => vi.mocked(openTunnel).mockResolvedValueOnce(slow)],
  ['an approval that timed out', 'timeout', () => vi.mocked(openTunnel).mockRejectedValueOnce(new Failure('timeout'))],
] as const)('%s keeps the one-time link, so Retry reconnects instead of reporting it revoked', async (_, problem, fail) => {
  fail()
  vi.mocked(openTunnel).mockResolvedValueOnce(pipe)
  await pair()
  expect(screen.getByText(w(problem))).toBeTruthy()
  await act(async () => {
    fireEvent.click(screen.getByText(t('automation.history.retry')))
  })
  expect(screen.queryByText(w('revoked'))).toBeNull()
  expect(screen.getByText('Review')).toBeTruthy()
  const proofs = vi.mocked(openTunnel).mock.calls.map(([call]) => call.proof)
  expect(proofs).toHaveLength(2)
  expect(proofs[1]).toBe(proofs[0])
})

test('a declined or revoked one-time link is still forgotten', async () => {
  vi.mocked(openTunnel).mockRejectedValueOnce(new Failure('denied'))
  await pair()
  expect(screen.getByText(w('denied'))).toBeTruthy()
  expect(screen.queryByText(t('automation.history.retry'))).toBeNull()
  expect(screen.queryByText(new RegExp(w('forgetTemporary')))).toBeNull()
})
