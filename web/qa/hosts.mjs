// The real desktop relay runs with temporary identities, fake OS ports and local sockets.
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { resolve } from 'node:path'
import assert from 'node:assert/strict'

export function hosts(post) {
  const root = resolve(import.meta.dirname, '..')
  const rust = spawn('cargo', ['run', '-q', '-p', 'mighty-remote', '--example', 'web_qa'], {
    cwd: resolve(root, '../native/tauri'),
    stdio: ['pipe', 'pipe', 'inherit'],
  })
  const exit = once(rust, 'exit')
  const lines = createInterface({ input: rust.stdout })[Symbol.asyncIterator]()
  async function command(name) {
    rust.stdin.write(name + '\n')
    for (;;) {
      const message = await lines.next()
      assert.ok(!message.done, 'Fixture exited')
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
