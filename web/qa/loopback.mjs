// A real web client talking to the Rust host. Fake OS adapters, temporary profiles and loopback sockets only.
import { startAccounts } from './account.mjs'
import { createServer } from 'vite'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { resolve } from 'node:path'
import assert from 'node:assert/strict'
import { setTimeout as wait } from 'node:timers/promises'

const root = resolve(import.meta.dirname, '..')
const vite = await createServer({ root, server: { middlewareMode: true, hmr: false, watch: null }, appType: 'custom' })
const rust = spawn('cargo', ['run', '-q', '-p', 'mighty-remote', '--example', 'web_qa'], {
  cwd: resolve(root, '../native/tauri'),
  stdio: ['pipe', 'pipe', 'inherit'],
})
const exit = once(rust, 'exit')
const lines = createInterface({ input: rust.stdout })[Symbol.asyncIterator]()
let api
async function command(name) {
  rust.stdin.write(name + '\n')
  for (;;) {
    const message = await lines.next()
    assert.ok(!message.done, 'Fixture exited')
    const reply = JSON.parse(message.value)
    if (!reply.route) return reply
    rust.stdin.write((await api.host(reply)) + '\n')
  }
}
const deadline = setTimeout(() => rust.kill(), 300_000)
let desk, other
try {
  const { Desk } = await vite.ssrLoadModule('/src/desk.ts')
  const { parseInvitation, openTunnel } = await vite.ssrLoadModule('/src/relay.ts')
  const { detail, submitted } = await vite.ssrLoadModule('/src/sessions.ts')
  const { relay } = await vite.ssrLoadModule('/src/protocol.ts')
  const machines = (await command('loopback-qa')).map(({ url, invitation }) => {
    assert.ok(/^ws:\/\/127\.0\.0\.1:\d+$/.test(url))
    return { url, ...parseInvitation(JSON.stringify(invitation), 'Browser QA') }
  })
  const [a, b] = machines
  const open = (host, events, signal) => {
    const target = machines.find((item) => item.host.serverId === host.serverId)
    assert.ok(target)
    return openTunnel({
      host,
      events,
      signal,
      proof: target.proof,
      open: (url) => {
        assert.ok(url.startsWith(relay + '/ws?'))
        return new WebSocket(target.url + url.slice(relay.length))
      },
    })
  }
  const current = (client) => {
    const view = client.snapshot()
    if (view.kind !== 'online') throw new Error('Unexpected connection state ' + view.kind + ' ' + (view.problem ?? ''))
    return view
  }
  const log = async (client) => {
    const data = await client.read(current(client), '/m1/sessions/same', detail)
    return data.entries.at(-1)?.text
  }
  desk = new Desk(open)
  other = new Desk(open)
  const approvals = []
  desk.subscribe(() => {
    const view = desk.snapshot()
    if (view.kind === 'pending') approvals.push(view.host.platform)
  })
  await desk.select(a.host)
  assert.equal(await log(desk), 'darwin')
  const stale = current(desk)
  await desk.select(b.host)
  assert.equal(await log(desk), 'win32')
  await assert.rejects(desk.command(stale, '/m1/sessions/same/submit', { text: 'must stay local' }), {
    reason: 'offline',
  })
  await other.select(b.host)
  const decide = (client, allow) =>
    client.command(
      current(client),
      '/m1/sessions/same/permission',
      { requestId: 'decision', runId: 'same', allow },
      'respond',
    )
  const responses = await Promise.allSettled([decide(desk, true), decide(other, false)])
  assert.equal(responses.filter((r) => r.status === 'fulfilled' && r.value.ok).length, 1)
  assert.equal(responses.filter((r) => r.status === 'rejected' && r.reason.status === 409).length, 1)
  const task = await desk.command(current(desk), '/m1/sessions/same/submit', { text: 'only the second test folder' })
  assert.equal(submitted.parse(task).runId, 'run')
  desk.disconnect()
  await desk.select(a.host)
  assert.equal(await log(desk), 'darwin')
  await desk.select(b.host)
  assert.equal(await log(desk), 'only the second test folder')
  assert.deepEqual(approvals, ['darwin', 'win32'])
  const expectedCounts = [
    { actions: 0, answers: 0, marker: false },
    { actions: 1, answers: 1, marker: true },
  ]
  assert.deepEqual(await command('counts'), expectedCounts)
  // The same public keys now come from an actual account with account-specific browser grants.
  api = await startAccounts()
  const { register, signIn, signOut, loadAccount } = await vite.ssrLoadModule('/src/account.ts')
  assert.equal((await register()).length, 32)
  await signOut()
  await signIn()
  let account = await loadAccount()
  async function link(account, host, key) {
    const first = await command('begin' + key)
    assert.equal((await command('poll' + key)).linked, false)
    const item = await account.inspect(first.code)
    assert.equal(item.fingerprint, first.fingerprint)
    assert.equal(item.serverId, host.serverId)
    await account.confirm(first.code, item)
    assert.equal((await command('poll' + key)).linked, true)
  }
  const keys = ['', '-pc']
  for (const [index, { host }] of machines.entries()) await link(account, host, keys[index])
  const reloaded = await loadAccount()
  assert.equal(account.device, reloaded.device)
  assert.equal(reloaded.computers.length, 2)
  account = reloaded
  const pending = []
  const sessions = []
  try {
    for (const machine of machines) {
      const { host } = machine
      let browserAccount = account
      const browser = new Desk(async (host, events, signal) =>
        openTunnel({
          host,
          events,
          signal,
          proof: await browserAccount.proof(host),
          open: (url) => new WebSocket(machine.url + url.slice(relay.length)),
        }),
      )
      sessions.push(browser)
      browser.subscribe(() => {
        if (browser.snapshot().kind === 'pending') pending.push(host.platform)
      })
      await browser.select(host)
      assert.equal(current(browser).data.sessions[0].id, 'same')
      browser.disconnect()
      browserAccount = await loadAccount()
      await browser.select(host)
      current(browser)
      browser.disconnect()
      api.outage(true)
      await browser.select(host)
      current(browser)
      api.outage(false)
    }
    assert.deepEqual(pending, ['darwin', 'win32'])
    await account.revoke(account.device)
    for (const key of ['', '-pc']) assert.equal((await command('sync' + key)).synced, true)
    for (let n = 0; n < 100 && sessions.some((c) => c.snapshot().kind !== 'error'); n++) await wait(30)
    for (const client of sessions) assert.equal(client.snapshot().problem, 'revoked')
    for (const key of ['', '-pc']) assert.equal((await command('unlink' + key)).unlinked, true)
    // A revoked browser can still hold a *signed* but invalid certificate. Relink both hosts with
    // a fresh login and check the first handshake before the next periodic revocation sync.
    await signIn()
    const fresh = await loadAccount()
    assert.notEqual(fresh.device, account.device)
    assert.equal(fresh.account, account.account)
    for (const [index, { host }] of machines.entries()) {
      const key = keys[index]
      await link(fresh, host, key)
      api.outage(true)
      await sessions[index].select(host)
      assert.equal(sessions[index].snapshot().problem, 'revoked')
      api.outage(false)
      assert.equal((await command('unlink' + key)).unlinked, true)
    }
    assert.deepEqual(pending, ['darwin', 'win32'])
    // Neither operation changes invitation-based scopes or actions.
    current(desk)
    current(other)
    console.log(
      'Passkey → account API → signed web device → two Rust hosts passed, including reload, account outage and revocation',
    )
  } finally {
    sessions.forEach((c) => c.disconnect())
  }
  await command('off')
  assert.deepEqual(await command('counts'), expectedCounts)
  for (let n = 0; n < 100 && [desk, other].some((client) => client.snapshot().kind !== 'error'); n++) await wait(30)
  for (const client of [desk, other]) assert.equal(client.snapshot().problem, 'revoked')
  await desk.select(a.host)
  assert.equal(await log(desk), 'darwin')
  console.log(
    'Browser ↔ Rust passed for two simulated hosts, one decision, one marker, reconnect and both-tab revocation',
  )
} finally {
  api?.close()
  desk?.disconnect()
  other?.disconnect()
  rust.stdin.end('done\n')
  await vite.close()
  const [exitCode] = await exit
  clearTimeout(deadline)
  assert.equal(exitCode, 0)
}
