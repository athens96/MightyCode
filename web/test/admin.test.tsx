// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, test, vi } from 'vitest'
import { Admin } from '../src/Admin'
import type { Administer, Member, Overview } from '../src/account'
import { Failure } from '../src/protocol'
import { t, w } from '../src/i18n'

afterEach(cleanup)

const overview: Overview = {
  release: 'web-1a2b3c4',
  started: 1_765_000_000,
  now: 1_765_086_400,
  node: 'v24.15.0',
  dbBytes: 2_500_000,
  backup: { last: 1_765_080_000, count: 7 },
  signup: 'approval',
  accounts: { total: 4, active: 2, pending: 1, blocked: 1 },
  hosts: 3,
  devices: 5,
  sessions: 6,
  events: { signIn: 11, denied: 2, rateLimit: 1 },
}
const member = (id: string, change: Partial<Member>): Member => ({
  id,
  email: id + '@example.com',
  name: null,
  status: 'active',
  admin: false,
  created: 1_765_000_000,
  seen: 1_765_080_000,
  hosts: 1,
  devices: 1,
  google: true,
  ...change,
})
const members = [
  member('waiting', { status: 'pending' }),
  member('owner', { admin: true }),
  member('person', {}),
  member('stopped', { status: 'blocked', google: false }),
]
function calls(): Administer {
  return {
    overview: vi.fn(async () => overview),
    accounts: vi.fn(async () => members),
    act: vi.fn(async () => ({ ok: true as const })),
    signup: vi.fn(async () => ({ ok: true as const })),
  }
}
const row = (email: string) => screen.getByText(email).closest('li') as HTMLElement
async function open(admin: Administer) {
  const close = vi.fn()
  await act(async () => {
    render(<Admin admin={admin} close={close} />)
  })
  return close
}

test('the admin screen shows the service status and every account, pending first', async () => {
  const admin = calls()
  await open(admin)
  expect(screen.getByText(w('serviceStatus'))).toBeTruthy()
  expect(screen.getByText('web-1a2b3c4')).toBeTruthy()
  expect(screen.getByText('Node.js v24.15.0')).toBeTruthy()
  expect(screen.getByText(w('backups', { count: '7' }))).toBeTruthy()
  expect(screen.getByText(w('signIns')).nextElementSibling?.textContent).toBe('11')
  const rows = Array.from(document.querySelectorAll('.member strong'), (e) => e.textContent)
  expect(rows).toEqual(members.map((m) => m.email))
  expect(within(row('waiting@example.com')).getByText(w('statusPending'))).toBeTruthy()
  expect(within(row('stopped@example.com')).getByText(w('passkeyOnly'), { exact: false })).toBeTruthy()
})

test('the Rust service reports its own runtime including during a mixed client rollout', async () => {
  const admin = calls()
  admin.overview = vi.fn(async () => ({ ...overview, runtime: 'Rust · mighty-code-auth 0.1.0' }))
  await open(admin)
  expect(screen.getByText('Rust · mighty-code-auth 0.1.0')).toBeTruthy()
  expect(screen.queryByText('Node.js v24.15.0')).toBeNull()
})

test('an administrator row has no actions', async () => {
  await open(calls())
  const owner = row('owner@example.com')
  expect(within(owner).queryAllByRole('button')).toHaveLength(0)
  expect(within(owner).getByText(w('administrator'))).toBeTruthy()
})

test('each action sends the account and the action, then reloads the list and the status', async () => {
  const admin = calls()
  await open(admin)
  const press = async (email: string, word: Parameters<typeof w>[0]) => {
    await act(async () => {
      fireEvent.click(within(row(email)).getByText(w(word)))
    })
  }
  const confirm = () =>
    act(async () => {
      fireEvent.click(screen.getByText(w('confirm')))
    })
  await press('waiting@example.com', 'approve')
  // Blocking and signing out everywhere ask first (MC-515).
  await press('person@example.com', 'block')
  expect(admin.act).toHaveBeenCalledTimes(1)
  expect(screen.getByText(w('blockHelp'))).toBeTruthy()
  await confirm()
  await press('person@example.com', 'signOutEverywhere')
  expect(screen.getByText(w('signOutHelp'))).toBeTruthy()
  await confirm()
  await press('stopped@example.com', 'unblock')
  expect(vi.mocked(admin.act).mock.calls).toEqual([
    ['waiting', 'approve'],
    ['person', 'block'],
    ['person', 'signout'],
    ['stopped', 'unblock'],
  ])
  expect(admin.overview).toHaveBeenCalledTimes(5)
  expect(admin.accounts).toHaveBeenCalledTimes(5)
})

test('deleting an account asks first, and a cancel sends nothing', async () => {
  const admin = calls()
  await open(admin)
  await act(async () => {
    fireEvent.click(within(row('person@example.com')).getByText(w('deleteAccount')))
  })
  expect(admin.act).not.toHaveBeenCalled()
  expect(screen.getByText(w('memberDeleteHelp'))).toBeTruthy()
  await act(async () => {
    fireEvent.click(screen.getByText(w('cancel')))
  })
  expect(screen.queryByText(w('memberDeleteHelp'))).toBeNull()
  await act(async () => {
    fireEvent.click(within(row('person@example.com')).getByText(w('deleteAccount')))
  })
  await act(async () => {
    fireEvent.click(screen.getByText(w('confirm')))
  })
  expect(vi.mocked(admin.act).mock.calls).toEqual([['person', 'delete']])
})

test('the sign-up mode shows the current one and sends a change', async () => {
  const admin = calls()
  await open(admin)
  expect(screen.getByText(w('signupApproval')).getAttribute('aria-pressed')).toBe('true')
  await act(async () => {
    fireEvent.click(screen.getByText(w('signupApproval')))
  })
  expect(admin.signup).not.toHaveBeenCalled()
  // Opening sign-up to anyone applies at once; closing it asks first (MC-515).
  await act(async () => {
    fireEvent.click(screen.getByText(w('signupOpen')))
  })
  expect(admin.signup).toHaveBeenCalledWith('open')
  await act(async () => {
    fireEvent.click(screen.getByText(w('signupClosed')))
  })
  expect(admin.signup).toHaveBeenCalledTimes(1)
  expect(screen.getByText(w('closeSignupHelp'))).toBeTruthy()
  await act(async () => {
    fireEvent.click(screen.getByText(w('confirm')))
  })
  expect(admin.signup).toHaveBeenLastCalledWith('closed')
  expect(admin.overview).toHaveBeenCalledTimes(3)
})

test('a refused action is explained and the list stays', async () => {
  const admin = calls()
  vi.mocked(admin.act).mockRejectedValue(new Failure('protectedAccount'))
  await open(admin)
  await act(async () => {
    fireEvent.click(within(row('person@example.com')).getByText(w('block')))
  })
  await act(async () => {
    fireEvent.click(screen.getByText(w('confirm')))
  })
  expect(screen.getByRole('alert').textContent).toContain(w('protectedAccount'))
  expect(screen.getByText('person@example.com')).toBeTruthy()
})

test('close returns to the page', async () => {
  const close = await open(calls())
  fireEvent.click(screen.getByText(t('common.close')))
  expect(close).toHaveBeenCalledTimes(1)
})

test('a confirmation takes focus on Cancel, Escape closes it and focus returns to the button that opened it', async () => {
  const admin = calls()
  await open(admin)
  const opener = within(row('person@example.com')).getByText(w('block')) as HTMLButtonElement
  opener.focus()
  await act(async () => {
    fireEvent.click(opener)
  })
  const group = screen.getByRole('group', { name: w('block') + ' · person@example.com' })
  expect(document.activeElement).toBe(within(group).getByText(w('cancel')))
  await act(async () => {
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' })
  })
  expect(screen.queryByText(w('blockHelp'))).toBeNull()
  expect(document.activeElement).toBe(opener)
  expect(admin.act).not.toHaveBeenCalled()
})
