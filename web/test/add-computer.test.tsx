// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import fixture from '../../native/contracts/fixtures/link-pictures.json'
import { App } from '../src/App'
import { loadAccount, type Account } from '../src/account'
import { t, w } from '../src/i18n'
import { pictures } from '../src/linking'
import { Failure, label } from '../src/protocol'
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
  history.replaceState(null, '', '/')
})

const vector = fixture.vectors[0]!
const machine = { ...mac, fingerprint: vector.fingerprint }
const ticket = 't'.repeat(43)
const now = () => Math.floor(Date.now() / 1000)
function account(change: Partial<Account> = {}): Account {
  return {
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
    proof: vi.fn(async () => {
      throw new Failure('denied')
    }),
    nearby: vi.fn(async () => ({ now: now(), computers: [] })),
    claim: vi.fn(async () => machine),
    ...change,
  }
}
const pending = () => ({
  now: now(),
  computers: [{ ticket, name: 'Studio', platform: 'darwin' as const, fingerprint: vector.fingerprint, expires: now() + 250 }],
})
async function open(user: Account) {
  vi.useFakeTimers()
  vi.mocked(loadAccount).mockResolvedValue(user)
  await act(async () => {
    render(<App />)
  })
}
const wait = (ms: number) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(ms)
  })

test('the card asks for nearby computers, shows their pictures and time, and adds one that then opens', async () => {
  const user = account()
  vi.mocked(user.nearby).mockResolvedValue(pending())
  await open(user)
  expect(screen.getByRole('heading', { name: w('addComputer') })).toBeTruthy()
  expect(user.nearby).toHaveBeenCalledTimes(1)
  expect(screen.getByText('Studio')).toBeTruthy()
  expect(screen.getByRole('img', { name: w('pictures') + ': ' + pictures(vector.fingerprint).join(' ') })).toBeTruthy()
  expect(pictures(vector.fingerprint).join('')).toBe(vector.pictures)
  expect(screen.getByText(w('timeLeft', { time: '4:10' }))).toBeTruthy()
  await wait(1000)
  expect(screen.getByText(w('timeLeft', { time: '4:09' }))).toBeTruthy()
  // The countdown is not a live region.
  expect(screen.getByText(w('timeLeft', { time: '4:09' })).closest('[role=status],[aria-live]')).toBeNull()
  await wait(3000)
  expect(user.nearby).toHaveBeenCalledTimes(2)
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: w('addThis') + ' · Studio' }))
  })
  expect(user.claim).toHaveBeenCalledWith(ticket, vector.fingerprint)
  expect(screen.getByText(w('allowWait'))).toBeTruthy()
  // Waiting for the computer, the card asks the profile and not for nearby computers.
  const asked = vi.mocked(user.nearby).mock.calls.length
  await wait(3000)
  expect(user.nearby).toHaveBeenCalledTimes(asked)
  expect(user.proof).not.toHaveBeenCalled()
  vi.mocked(loadAccount).mockResolvedValue({ ...user, computers: [machine] })
  await wait(3000)
  expect(user.proof).toHaveBeenCalledTimes(1)
  expect(screen.getByRole('heading', { name: label(machine) })).toBeTruthy()
})

test('#add-computer opens the card once, leaves the address and history, and a hidden page does not ask', async () => {
  history.replaceState(null, '', '/#add-computer')
  const before = history.length
  const user = account({ computers: [machine] })
  await open(user)
  expect(location.hash).toBe('')
  expect(history.length).toBe(before)
  expect(screen.getByRole('heading', { name: w('addComputer') })).toBeTruthy()
  expect(user.nearby).toHaveBeenCalledTimes(1)
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
  await act(async () => {
    document.dispatchEvent(new Event('visibilitychange'))
  })
  await wait(12000)
  expect(user.nearby).toHaveBeenCalledTimes(1)
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible')
  await act(async () => {
    document.dispatchEvent(new Event('visibilitychange'))
  })
  expect(user.nearby).toHaveBeenCalledTimes(2)
  // Closed, it stops asking; the person can open it again.
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: t('common.close') }))
  })
  await wait(12000)
  expect(user.nearby).toHaveBeenCalledTimes(2)
  expect(screen.queryByRole('heading', { name: w('addComputer') })).toBeNull()
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: w('addComputer') }))
  })
  expect(user.nearby).toHaveBeenCalledTimes(3)
})

test('an account with computers keeps the card closed and asks for nothing until it opens', async () => {
  const user = account({ computers: [machine] })
  await open(user)
  await wait(12000)
  expect(user.nearby).not.toHaveBeenCalled()
  expect(screen.getByRole('button', { name: w('addComputer') })).toBeTruthy()
})

test('a pasted code is read in either format from a visible field, and the pictures come before linking', async () => {
  const user = account()
  await open(user)
  const field = screen.getByLabelText<HTMLInputElement>(w('code'))
  expect(field.type).toBe('text')
  const submit = screen.getByRole('button', { name: w('inspect') })
  fireEvent.change(field, { target: { value: 'o4hm asw' } })
  expect(field.value).toBe('04HM-ASW')
  expect(submit.hasAttribute('disabled')).toBe(true)
  fireEvent.change(field, { target: { value: '04hm-asw9' } })
  expect(field.value).toBe('04HM-ASW9')
  await act(async () => {
    fireEvent.click(submit)
  })
  expect(user.inspect).toHaveBeenCalledWith('04HMASW9')
  expect(screen.getByText(machine.fingerprint)).toBeTruthy()
  expect(screen.getByRole('img', { name: (text) => text.startsWith(w('pictures')) })).toBeTruthy()
  expect(document.body.textContent).not.toContain('04HM')
  await act(async () => {
    fireEvent.click(screen.getByText(w('confirmLink')))
  })
  expect(user.confirm).toHaveBeenCalledWith('04HMASW9', machine)
  expect(screen.getByText(w('allowWait'))).toBeTruthy()
})

test('an older app’s 12 hex digits still work, and a refused claim says why', async () => {
  const user = account({
    claim: vi.fn(async () => {
      throw new Failure('linkConflict')
    }),
  })
  vi.mocked(user.nearby).mockResolvedValue(pending())
  await open(user)
  fireEvent.change(screen.getByLabelText(w('code')), { target: { value: '12ab 3456 cdef' } })
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: w('inspect') }))
  })
  expect(user.inspect).toHaveBeenCalledWith('12AB3456CDEF')
  await act(async () => {
    fireEvent.click(screen.getByText(w('cancel')))
  })
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: w('addThis') + ' · Studio' }))
  })
  expect(screen.getByRole('alert').textContent).toContain(w('linkConflict'))
})
