// @vitest-environment jsdom
// MC-515: the account panel and the add-a-computer card stay usable from the keyboard and explain themselves (MC-511 U2, U3, U8, U9).
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import fixture from '../../native/contracts/fixtures/link-pictures.json'
import { App } from '../src/App'
import { fromKeyboard } from '../src/AddComputer'
import { loadAccount, type Account } from '../src/account'
import { w } from '../src/i18n'
import { Failure, label } from '../src/protocol'
import { mac } from './render'

vi.mock('../src/account', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../src/account')>()),
  loadAccount: vi.fn(),
}))

afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.resetAllMocks()
  history.replaceState(null, '', '/')
})

const machine = { ...mac, fingerprint: fixture.vectors[0]!.fingerprint }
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
    unlink: vi.fn(async () => ({ ok: true as const })),
    remove: async () => ({ ok: true }),
    proof: vi.fn(async () => {
      throw new Failure('denied')
    }),
    nearby: vi.fn(async () => ({ now: now(), computers: [] })),
    claim: vi.fn(async () => machine),
    ...change,
  }
}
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
const panel = () => document.querySelector<HTMLFieldSetElement>('fieldset.account')!

test('waiting for the computer polls in the background: the panel stays enabled, quiet and focused', async () => {
  const user = account()
  await open(user)
  fireEvent.change(screen.getByLabelText(w('code')), { target: { value: '04hm-asw9' } })
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: w('inspect') }))
  })
  await act(async () => {
    fireEvent.click(screen.getByText(w('confirmLink')))
  })
  expect(screen.getByText(w('allowWait'))).toBeTruthy()
  const signOut = screen.getByRole('button', { name: w('signOut') })
  signOut.focus()
  const polls = vi.mocked(loadAccount).mock.calls.length
  for (let i = 0; i < 3; i++) {
    await wait(3000)
    expect(panel().disabled).toBe(false)
    expect(screen.queryByText(w('accountBusy'))).toBeNull()
    expect(document.activeElement).toBe(signOut)
  }
  expect(vi.mocked(loadAccount).mock.calls.length).toBe(polls + 3)
})

test('checking a code moves focus to the pictures, and the waiting step takes it after linking', async () => {
  const user = account()
  await open(user)
  fireEvent.change(screen.getByLabelText(w('code')), { target: { value: '04hm-asw9' } })
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: w('inspect') }))
  })
  expect(document.activeElement?.classList.contains('candidate')).toBe(true)
  expect(screen.getByText(w('codeLife'))).toBeTruthy()
  await act(async () => {
    fireEvent.click(screen.getByText(w('confirmLink')))
  })
  expect(document.activeElement?.textContent).toContain(w('allowWait'))
})

test('a wrong code stays in the field to be corrected', async () => {
  const user = account({
    inspect: vi.fn(async () => {
      throw new Failure('linkExpired')
    }),
  })
  await open(user)
  const field = screen.getByLabelText<HTMLInputElement>(w('code'))
  fireEvent.change(field, { target: { value: '04hm-asw9' } })
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: w('inspect') }))
  })
  expect(screen.getByRole('alert').textContent).toContain(w('linkExpired'))
  expect(screen.getByLabelText<HTMLInputElement>(w('code')).value).toBe('04HM-ASW9')
})

test('the code field reads a Korean keyboard, names letters a code cannot have, and Backspace steps over the dash', async () => {
  await open(account())
  const field = screen.getByLabelText<HTMLInputElement>(w('code'))
  // ㅁ is the A key and ㅏ the K key: 마 is "AK".
  fireEvent.change(field, { target: { value: '마ㅠ', selectionStart: 2 } })
  expect(field.value).toBe('AKB')
  expect(screen.getByText(w('codeHangul'))).toBeTruthy()
  fireEvent.change(field, { target: { value: 'abcd-efgu' } })
  expect(screen.getByRole('alert').textContent).toBe(w('codeLetters', { letters: 'U' }))
  expect(field.getAttribute('aria-invalid')).toBe('true')
  fireEvent.change(field, { target: { value: 'abcd-efgh' } })
  expect(screen.queryByRole('alert')).toBeNull()
  field.setSelectionRange(5, 5)
  fireEvent.keyDown(field, { key: 'Backspace' })
  expect(field.value).toBe('ABCE-FGH')
  expect(field.selectionStart).toBe(3)
  fireEvent.change(field, { target: { value: 'ａｂｃｄ' } })
  expect(field.value).toBe('ABCD')
  fireEvent.change(field, { target: { value: 'あ' } })
  expect(screen.getByText(w('codeLatin'))).toBeTruthy()
})

test('Korean keys map to the Latin keys under them, compound vowels and final consonants included', () => {
  expect(fromKeyboard('ㅁㅠㅊㅇ')).toEqual({ latin: 'ABCD', hangul: true })
  expect(fromKeyboard('뫄')).toEqual({ latin: 'AHK', hangul: true })
  expect(fromKeyboard('닭')).toEqual({ latin: 'EKFR', hangul: true })
  expect(fromKeyboard('04HM')).toEqual({ latin: '04HM', hangul: false })
})

test('a nearby request that runs out says so', async () => {
  const user = account()
  vi.mocked(user.nearby).mockResolvedValue({
    now: now(),
    computers: [{ ticket: 't'.repeat(43), name: 'Studio', platform: 'darwin', fingerprint: machine.fingerprint, expires: now() + 3 }],
  })
  await open(user)
  expect(screen.getByText('Studio')).toBeTruthy()
  expect(screen.queryByText(w('nearbyExpired'))).toBeNull()
  vi.mocked(user.nearby).mockImplementation(async () => ({ now: now(), computers: [] }))
  await wait(4000)
  expect(screen.queryByText('Studio')).toBeNull()
  expect(screen.getByText(w('nearbyExpired'))).toBeTruthy()
})

test('unlinking asks under the computer: Cancel takes focus, Escape closes and focus returns, the list stays open', async () => {
  const user = account({ computers: [machine] })
  await open(user)
  const details = screen.getByText(w('devicesAndAccount')).closest('details')!
  details.open = true
  const unlink = within(details).getByRole('button', { name: w('unlink') })
  unlink.focus()
  await act(async () => {
    fireEvent.click(unlink)
  })
  const group = screen.getByRole('group', { name: w('unlink') + ' · ' + label(machine) })
  expect(document.activeElement).toBe(within(group).getByRole('button', { name: w('cancel') }))
  await act(async () => {
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' })
  })
  expect(screen.queryByRole('group', { name: w('unlink') + ' · ' + label(machine) })).toBeNull()
  expect(document.activeElement).toBe(unlink)
  expect(details.open).toBe(true)
  expect(user.unlink).not.toHaveBeenCalled()
})

test('#add-computer brings the card into view and focus', async () => {
  history.replaceState(null, '', '/#add-computer')
  const scroll = vi.fn()
  Element.prototype.scrollIntoView = scroll
  await open(account({ computers: [machine] }))
  const card = screen.getByRole('heading', { name: w('addComputer') }).closest('section')!
  expect(document.activeElement).toBe(card)
  expect(scroll).toHaveBeenCalledTimes(1)
})

test('closed sign-up does not invite a new account', async () => {
  history.replaceState(null, '', '/#signin=closed')
  vi.useFakeTimers()
  vi.mocked(loadAccount).mockRejectedValue(new (await import('../src/account')).Unauthorized())
  await act(async () => {
    render(<App />)
  })
  expect(screen.getByText(w('signinClosed'))).toBeTruthy()
  expect(screen.getByText(w('googleHelpClosed'))).toBeTruthy()
  expect(screen.queryByText(w('googleHelp'))).toBeNull()
})
