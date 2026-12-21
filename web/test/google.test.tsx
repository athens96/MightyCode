// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import { App } from '../src/App'
import { administer, google, loadAccount, signIn, Unauthorized, type Account, type Administer } from '../src/account'
import { t, w } from '../src/i18n'

vi.mock('../src/account', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../src/account')>()),
  loadAccount: vi.fn(),
  signIn: vi.fn(),
  google: vi.fn(),
  administer: vi.fn(),
}))

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
  history.replaceState(null, '', '/')
})

const id = 'a'.repeat(43)
const active = (change: Partial<Account> = {}): Account => ({
  account: id,
  challenge: 'b'.repeat(43),
  device: 'c'.repeat(43),
  computers: [],
  devices: [],
  email: 'person@example.com',
  name: 'Person',
  status: 'active',
  admin: false,
  google: true,
  inspect: vi.fn(),
  confirm: vi.fn(),
  revoke: vi.fn(),
  unlink: vi.fn(),
  remove: vi.fn(),
  proof: vi.fn(),
  nearby: vi.fn(async () => ({ now: Date.now() / 1000, computers: [] })),
  claim: vi.fn(),
  ...change,
})
async function open() {
  await act(async () => {
    render(<App />)
  })
}

test('the Google result in the address is read once, taken out of the address and history, and explained', async () => {
  history.replaceState(null, '', '/#signin=taken')
  const before = history.length
  vi.mocked(loadAccount).mockRejectedValue(new Unauthorized())
  await open()
  expect(location.hash).toBe('')
  expect(location.href).not.toContain('signin')
  expect(history.length).toBe(before)
  expect(screen.getByRole('alert').textContent).toBe(w('signinTaken'))
  expect(screen.getByText(w('googleLogin'))).toBeTruthy()
  expect(loadAccount).toHaveBeenCalledTimes(1)
})

test.each([
  ['closed', 'signinClosed'],
  ['blocked', 'signinBlocked'],
  ['failed', 'signinFailed'],
  ['cancelled', 'signinCancelled'],
] as const)('#signin=%s shows its own message', async (result, word) => {
  history.replaceState(null, '', '/#signin=' + result)
  vi.mocked(loadAccount).mockRejectedValue(new Unauthorized())
  await open()
  expect(location.hash).toBe('')
  expect(screen.getByText(w(word))).toBeTruthy()
})

test('an ok result shows no message, and an unrelated hash stays', async () => {
  history.replaceState(null, '', '/#signin=ok')
  vi.mocked(loadAccount).mockRejectedValue(new Unauthorized())
  await open()
  expect(location.hash).toBe('')
  expect(screen.queryByRole('alert')).toBeNull()
  cleanup()
  history.replaceState(null, '', '/#elsewhere')
  await open()
  expect(location.hash).toBe('#elsewhere')
})

test('the sign-in screen offers Google first, and no passkey account creation or recovery code', async () => {
  vi.mocked(loadAccount).mockRejectedValue(new Unauthorized())
  await open()
  const buttons = screen.getAllByRole('button').map((b) => b.textContent)
  expect(buttons).toContain(w('googleLogin'))
  expect(buttons).toContain(w('login'))
  expect(document.querySelector('input[name=code]')).toBeNull()
  await act(async () => {
    fireEvent.click(screen.getByText(w('googleLogin')))
  })
  expect(google).toHaveBeenCalledWith(undefined)
})

test('a pending account waits for the administrator and loads nothing else', async () => {
  vi.mocked(loadAccount).mockResolvedValue({ status: 'pending', account: id, email: 'new@example.com', name: null })
  await open()
  expect(screen.getByText(w('signedInAs', { email: 'new@example.com' }))).toBeTruthy()
  expect(screen.getByText(w('pendingHelp'))).toBeTruthy()
  expect(screen.getByText(w('statusPending'))).toBeTruthy()
  expect(screen.getByText(w('signOut'))).toBeTruthy()
  expect(screen.queryByLabelText(w('code'))).toBeNull()
  expect(screen.queryByText(w('manage'))).toBeNull()
  vi.mocked(loadAccount).mockResolvedValue(active())
  await act(async () => {
    fireEvent.click(screen.getByText(w('refresh')))
  })
  expect(screen.getByLabelText(w('code'))).toBeTruthy()
})

test('a blocked account sees that it is blocked and can only sign out', async () => {
  vi.mocked(loadAccount).mockResolvedValue({ status: 'blocked', account: id, email: 'gone@example.com', name: null })
  await open()
  expect(screen.getByText(w('signinBlocked'))).toBeTruthy()
  expect(screen.getByText(w('statusBlocked'))).toBeTruthy()
  expect(screen.getByText(w('signOut'))).toBeTruthy()
  expect(screen.queryByText(w('refresh'))).toBeNull()
  expect(screen.queryByLabelText(w('code'))).toBeNull()
})

test('an older passkey account signs in and is asked to connect Google, which links to that account', async () => {
  vi.mocked(loadAccount).mockRejectedValueOnce(new Unauthorized()).mockResolvedValue(active({ google: false }))
  await open()
  expect(screen.queryByText(w('connectGoogleHelp'))).toBeNull()
  await act(async () => {
    fireEvent.click(screen.getByText(w('login')))
  })
  expect(signIn).toHaveBeenCalledTimes(1)
  expect(screen.getByText(w('connectGoogleHelp'))).toBeTruthy()
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: w('connectGoogle') }))
  })
  expect(google).toHaveBeenCalledWith(id)
})

test('a Google account sees no connect card', async () => {
  vi.mocked(loadAccount).mockResolvedValue(active())
  await open()
  expect(screen.queryByText(w('connectGoogleHelp'))).toBeNull()
})

test('only an administrator gets the admin entry, which opens and closes the admin screen', async () => {
  vi.mocked(loadAccount).mockResolvedValue(active())
  await open()
  expect(screen.queryByText(w('manage'))).toBeNull()
  expect(administer).not.toHaveBeenCalled()
  cleanup()
  const calls: Administer = {
    overview: vi.fn(() => new Promise<never>(() => {})),
    accounts: vi.fn(async () => []),
    act: vi.fn(),
    signup: vi.fn(),
  }
  vi.mocked(administer).mockReturnValue(calls)
  vi.mocked(loadAccount).mockResolvedValue(active({ admin: true }))
  await open()
  expect(administer).toHaveBeenCalledWith(id)
  expect(calls.overview).not.toHaveBeenCalled()
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: w('manage') }))
  })
  expect(calls.overview).toHaveBeenCalledTimes(1)
  expect(screen.queryByText(w('linkHow'))).toBeNull()
  await act(async () => {
    fireEvent.click(screen.getByText(t('common.close')))
  })
  expect(screen.getByText(w('linkHow'))).toBeTruthy()
})
