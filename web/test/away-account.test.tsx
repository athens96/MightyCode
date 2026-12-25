// @vitest-environment jsdom
// MC-546: whose computers this browser stores, from the page itself: the signed-in account's only, and gone with it.
import { act, cleanup, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { IDBFactory } from 'fake-indexeddb'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { App } from '../src/App'
import { loadAccount, signOut, Unauthorized, type Account } from '../src/account'
import { t, w } from '../src/i18n'
import { Failure, relay, type Computer, type Pipe } from '../src/protocol'
import { openTunnel } from '../src/relay'
import { mac, pc } from './render'

vi.mock('../src/account', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../src/account')>()),
  loadAccount: vi.fn(),
  signOut: vi.fn(),
}))
vi.mock('../src/relay', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../src/relay')>()),
  openTunnel: vi.fn(),
}))

class Channel {
  static all = new Set<Channel>()
  onmessage?: () => void
  constructor() {
    Channel.all.add(this)
  }
  postMessage() {
    for (const other of Channel.all) if (other !== this) other.onmessage?.()
  }
  close() {
    Channel.all.delete(this)
  }
}
beforeEach(() => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  vi.stubGlobal('BroadcastChannel', Channel)
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.resetAllMocks()
})

const account = (computers: Computer[] = [mac, pc], change: Partial<Account> = {}): Account => ({
  account: 'a'.repeat(43),
  challenge: 'b'.repeat(43),
  device: 'c'.repeat(43),
  computers: computers.map((host) => ({ ...host, fingerprint: 'cs1uhCLEB_ttCYaQ8RMLfe1-wvf14dML2dUh8BU2N5M' })),
  devices: [],
  email: 'person@example.test',
  name: 'Person',
  status: 'active',
  admin: false,
  google: true,
  inspect: vi.fn(),
  confirm: vi.fn(),
  revoke: async () => ({ ok: true }),
  unlink: vi.fn(async () => ({ ok: true as const })),
  remove: async () => ({ ok: true }),
  proof: async () => ({}) as never,
  nearby: vi.fn(async () => ({ now: 0, computers: [] })),
  claim: vi.fn(),
  ...change,
})
const pipe: Pipe = {
  device: 'web-test',
  close() {},
  async request(_, path) {
    if (path === '/m1/info') return fixture.info
    if (path === '/m1/state') return fixture.state
    throw new Failure('gone', 404)
  },
}
async function counts() {
  const db = await new Promise<IDBDatabase>((resolve) => {
    const request = indexedDB.open('mighty-web-cache', 1)
    // Nothing made the database: an empty one of the same shape.
    request.onupgradeneeded = () => ['keys', 'entries', 'bodies'].forEach((name) => request.result.createObjectStore(name))
    request.onsuccess = () => resolve(request.result)
  })
  const tx = db.transaction(['keys', 'entries', 'bodies'])
  const asked = ['keys', 'entries', 'bodies'].map((name) => tx.objectStore(name).count())
  await new Promise((done) => (tx.oncomplete = done))
  db.close()
  return asked.map(({ result }) => result)
}
const select = async (host: Computer) => {
  const list = await waitFor(() => {
    const found = document.querySelector<HTMLSelectElement>('.hosts select')
    if (!found || found.disabled) throw new Error('no list')
    return found
  })
  await userEvent.selectOptions(list, host.serverId)
}
const open = (user: Account) => {
  vi.mocked(loadAccount).mockResolvedValue(user)
  render(<App />)
}
/** A visit that left the computer's information and state in this browser. */
async function visited() {
  vi.mocked(openTunnel).mockResolvedValue(pipe)
  open(account())
  await select(mac)
  await screen.findByText('Review')
  await waitFor(async () => expect(await counts()).toEqual([1, 2, 2]))
}

test('a later visit shows the stored computer while it is out of reach, once the sign-in is confirmed', async () => {
  await visited()
  cleanup()
  const confirmed = Promise.withResolvers<Account>()
  vi.mocked(loadAccount).mockReturnValue(confirmed.promise)
  vi.mocked(openTunnel).mockRejectedValue(new Failure('offline'))
  render(<App />)
  await act(async () => {})
  expect(document.body.textContent).not.toContain('Review')
  await act(async () => confirmed.resolve(account()))
  await select(mac)
  expect(await screen.findByText('Review')).toBeTruthy()
  expect(screen.getByTestId('away').textContent).toContain(w('offline'))
  // Nothing of it for the other computer.
  await select(pc)
  await screen.findByText(w('offline'))
  expect(document.body.textContent).not.toContain('Review')
})

test('signing out deletes the records and the key', async () => {
  await visited()
  vi.mocked(signOut).mockResolvedValue(undefined as never)
  await userEvent.click(screen.getByRole('button', { name: w('disconnect') }))
  await userEvent.click(await screen.findByRole('button', { name: w('signOut') }))
  await waitFor(async () => expect(await counts()).toEqual([0, 0, 0]))
})

test('a sign-out in another tab takes the screen and the records, and nothing comes back', async () => {
  await visited()
  await act(async () => new Channel().postMessage())
  expect(document.body.textContent).not.toContain('Review')
  await waitFor(async () => expect(await counts()).toEqual([0, 0, 0]))
  await act(async () => void window.dispatchEvent(new Event('pagehide')))
  await new Promise((done) => setImmediate(done))
  expect(await counts()).toEqual([0, 0, 0])
})

test.each([
  ['nobody signed in', () => vi.mocked(loadAccount).mockRejectedValue(new Unauthorized())],
  ['an account that is blocked', () => vi.mocked(loadAccount).mockResolvedValue({ status: 'blocked', account: 'a'.repeat(43) } as never)],
])('a page opened with %s deletes what was left', async (_, answer) => {
  await visited()
  cleanup()
  answer()
  render(<App />)
  await waitFor(async () => expect(await counts()).toEqual([0, 0, 0]))
})

test('another account, a computer that left the list and one with another key lose what was stored', async () => {
  for (const next of [
    account([pc]),
    account([{ ...mac, publicKey: pc.publicKey }]),
    account([mac, pc], { account: 'z'.repeat(43) }),
  ]) {
    await visited()
    cleanup()
    open(next)
    await waitFor(async () => expect((await counts()).slice(1)).toEqual([0, 0]))
    expect((await counts())[0]).toBe(1)
    cleanup()
    vi.stubGlobal('indexedDB', new IDBFactory())
  }
})

test('a computer opened with a one-time paste is never stored, not even beside an account that has it', async () => {
  const { lastSeen: _, ...host } = mac
  const invitation = JSON.stringify({ ...host, relay, web: 1, code: 'J'.repeat(43) })
  for (const signedIn of [false, true]) {
    vi.mocked(openTunnel).mockResolvedValue(pipe)
    if (signedIn) open(account([mac]))
    else {
      vi.mocked(loadAccount).mockRejectedValue(new Unauthorized())
      render(<App />)
    }
    await waitFor(() => expect(document.querySelector<HTMLFieldSetElement>('fieldset.account')?.disabled ?? false).toBe(false))
    if (signedIn) await userEvent.click(await screen.findByRole('button', { name: w('addComputer') }))
    const field = await screen.findByLabelText<HTMLInputElement>(w('paste'))
    await userEvent.click(field)
    await userEvent.paste(invitation)
    await userEvent.click(screen.getByText(t('phone.pair.connect')))
    await screen.findByText('Review')
    await act(async () => void window.dispatchEvent(new Event('pagehide')))
    // Past the time the first write would come.
    await new Promise((done) => setTimeout(done, 500))
    expect((await counts()).slice(1)).toEqual([0, 0])
    cleanup()
  }
})

test('a browser without a database works as before', async () => {
  vi.stubGlobal('indexedDB', undefined)
  vi.mocked(openTunnel).mockRejectedValueOnce(new Failure('offline')).mockResolvedValue(pipe)
  open(account())
  await select(mac)
  await screen.findByText(w('offline'))
  expect(screen.queryByTestId('away')).toBeNull()
  await userEvent.click(screen.getByText(w('reconnect')))
  expect(await screen.findByText('Review')).toBeTruthy()
})
