// The real desktop relay runs with temporary identities, fake OS ports and local sockets.
import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { resolve } from 'node:path'
import assert from 'node:assert/strict'

const workspace = resolve(import.meta.dirname, '../../native/tauri')
let program
/** Builds the fixture once per run; the browser checks start six of them together. */
function built() {
  if (program) return program
  const told = execFileSync('cargo', ['build', '-p', 'mighty-remote', '--example', 'web_qa', '--message-format=json-render-diagnostics'], {
    cwd: workspace,
    encoding: 'utf8',
    maxBuffer: 1 << 28,
    stdio: ['ignore', 'pipe', 'inherit'],
  })
  const made = told.split('\n').filter(Boolean).map((line) => JSON.parse(line))
  program = made.findLast((message) => message.executable && message.target.name === 'web_qa')?.executable
  assert.ok(program, 'Cargo named no fixture')
  return program
}

export function hosts(post) {
  const rust = spawn(built(), { cwd: workspace, stdio: ['pipe', 'pipe', 'inherit'] })
  const exit = once(rust, 'exit')
  const lines = createInterface({ input: rust.stdout })[Symbol.asyncIterator]()
  async function command(name) {
    rust.stdin.write(name + '\n')
    for (;;) {
      const message = await lines.next()
      if (message.done) {
        const [code, signal] = await exit
        assert.fail(`Fixture exited during ${name.split(' ', 1)[0]}: ${signal ?? 'code ' + code}`)
      }
      const reply = JSON.parse(message.value)
      if (!reply.route) return reply
      rust.stdin.write((await post(reply)) + '\n')
    }
  }
  const deadline = setTimeout(() => rust.kill(), 300_000)
  return {
    command,
    async close() {
      rust.stdin.end('done\n')
      const [exitCode] = await exit
      clearTimeout(deadline)
      assert.equal(exitCode, 0)
    },
  }
}
