// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import { App } from '../src/App'
import { loadAccount, type Account } from '../src/account'
import { w } from '../src/i18n'
import { Failure, label, type Pipe } from '../src/protocol'
import { openTunnel, type Proof } from '../src/relay'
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

// The device id is the SHA-256 of the browser's key as base64url, the same shape as a computer's fingerprint.
const device = 'cs1uhCLEB_ttCYaQ8RMLfe1-wvf14dML2dUh8BU2N5M'
const proof: Proof = { present: async () => ({ kind: 'certificate', certificate: 'c', proof: 'p', name: 'n' }), remember() {} }

function account(): Account {
  const fail = async () => {
    throw new Failure('denied')
  }
  return {
    account: 'a'.repeat(43),
    challenge: 'b'.repeat(43),
    device,
    computers: [{ ...mac, fingerprint: device }],
    devices: [],
    email: 'person@example.com',
    name: 'Person',
    status: 'active',
    admin: false,
    google: true,
    inspect: fail,
    confirm: fail,
    revoke: async () => ({ ok: true }),
    unlink: async () => ({ ok: true }),
    remove: async () => ({ ok: true }),
    proof: vi.fn(async () => proof),
    nearby: async () => ({ now: 0, computers: [] }),
    claim: fail,
  }
}

// The computer puts the browser to its owner and has not answered yet.
function waiting(phone?: boolean) {
  vi.mocked(openTunnel).mockImplementation(async ({ events }) => {
    events.pending(phone)
    return new Promise<Pipe>(() => {})
  })
}

test('only when the computer says a phone can allow it too does the page say so (MC-393)', async () => {
  for (const phone of [true, false, undefined]) {
    waiting(phone)
    vi.mocked(loadAccount).mockResolvedValue(account())
    await act(async () => {
      render(<App />)
    })
    await act(async () => {
      fireEvent.click(screen.getAllByRole('button').find((b) => b.textContent?.includes(label(mac)))!)
    })
    expect(screen.getByText(w(phone ? 'pendingPhone' : 'pending'), { selector: 'p' })).toBeTruthy()
    expect(screen.queryByText(w(phone ? 'pending' : 'pendingPhone'))).toBeNull()
    cleanup()
  }
})
