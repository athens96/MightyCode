// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import { App } from '../src/App'
import { loadAccount, type Account } from '../src/account'
import { w } from '../src/i18n'
import { label } from '../src/protocol'
import { mac } from './render'

vi.mock('../src/account', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../src/account')>()),
  loadAccount: vi.fn(),
}))

afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.resetAllMocks()
})

const machine = { ...mac, fingerprint: 'f'.repeat(43) }
const first = () => {
  const account: Account = {
    account: 'a'.repeat(43),
    challenge: 'b'.repeat(43),
    device: 'c'.repeat(43),
    computers: [],
    devices: [],
    email: 'person@example.com',
    name: 'Person',
    status: 'active',
    admin: false,
    google: true,
    inspect: vi.fn(async () => machine),
    confirm: vi.fn(async () => {}),
    revoke: async () => ({ ok: true }),
    unlink: async () => ({ ok: true }),
    remove: async () => ({ ok: true }),
    proof: async () => {
      throw new Error('No relay connection until the person chooses the computer')
    },
    nearby: vi.fn(async () => ({ now: Date.now() / 1000, computers: [] })),
    claim: vi.fn(async () => machine),
  }
  return account
}
const code = '12AB3456CDEF'
async function preview(account: Account) {
  vi.useFakeTimers()
  vi.mocked(loadAccount).mockResolvedValue(account)
  await act(async () => {
    render(<App />)
  })
  expect(screen.getByText(w('linkHow'))).toBeTruthy()
  const field = screen.getByLabelText(w('code'))
  fireEvent.change(field, { target: { value: code.toLowerCase() } })
  await act(async () => {
    fireEvent.click(screen.getByText(w('inspect')))
  })
  expect(account.inspect).toHaveBeenCalledWith(code)
  expect(account.confirm).not.toHaveBeenCalled()
  expect(screen.getByText(machine.fingerprint)).toBeTruthy()
  expect(document.body.textContent).not.toContain(code)
}
async function waitForPoll() {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(3000)
  })
}
test('a slow host opens by itself only after the fingerprint is confirmed and the profile lists it (MC-510)', async () => {
  const account = first()
  const proof = vi.fn(account.proof)
  account.proof = proof
  await preview(account)
  await act(async () => {
    fireEvent.click(screen.getByText(w('confirmLink')))
  })
  expect(account.confirm).toHaveBeenCalledWith(code, machine)
  await waitForPoll()
  expect(screen.getByText(w('linked'))).toBeTruthy()
  expect(screen.getByText(w('allowWait'))).toBeTruthy()
  expect(proof).not.toHaveBeenCalled()
  vi.mocked(loadAccount).mockResolvedValue({ ...account, computers: [machine] })
  await waitForPoll()
  expect(screen.queryByText(w('linked'))).toBeNull()
  // The computer is opened so that the app asks to allow this browser.
  expect(proof).toHaveBeenCalledTimes(1)
  expect(screen.getByRole('heading', { name: label(machine) })).toBeTruthy()
  await waitForPoll()
  expect(loadAccount).toHaveBeenCalledTimes(3)
})
test('link confirmation is never replayed, and polling ends with manual recovery', async () => {
  const account = first()
  await preview(account)
  await act(async () => {
    fireEvent.click(screen.getByText(w('confirmLink')))
  })
  for (let i = 0; i < 10; i++) await waitForPoll()
  expect(screen.getByRole('alert').textContent).toContain(w('linkSlow'))
  const count = vi.mocked(loadAccount).mock.calls.length
  await waitForPoll()
  expect(loadAccount).toHaveBeenCalledTimes(count)
  expect(account.confirm).toHaveBeenCalledTimes(1)
  expect(screen.getByText(w('refresh'))).toBeTruthy()
})
test('dismissal in another tab clears the confirmation and stops account polling', async () => {
  let loggedOut: (() => void) | undefined
  vi.stubGlobal(
    'BroadcastChannel',
    class {
      set onmessage(value: () => void) {
        loggedOut = value
      }
      close() {}
    },
  )
  const account = first()
  await preview(account)
  expect(loggedOut).toBeTypeOf('function')
  await act(async () => {
    loggedOut?.()
  })
  expect(screen.queryByText(machine.fingerprint)).toBeNull()
  expect(screen.getByText(w('login'))).toBeTruthy()
  await waitForPoll()
  expect(account.confirm).not.toHaveBeenCalled()
  expect(loadAccount).toHaveBeenCalledTimes(1)
})
