import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { register } from '../hooks/register.ts'
import type { EngineEffects, On } from '../types/claude-code'

type Hook = (effects: EngineEffects, event: never, next: (event: never) => Promise<unknown>) => Promise<unknown>
type Sent = { event: string; agentId?: unknown; graph?: Record<string, unknown>; [key: string]: unknown }
const settle = () => new Promise(resolve => setTimeout(resolve, 0))

function setup(env: Record<string, string>) {
  const hooks = new Map<string, Hook>()
  const sent: Sent[] = []
  register(((name: string, callback: Hook) => hooks.set(name, callback)) as unknown as On, {})
  const effects: EngineEffects = {
    env: { get: async name => env[name] },
    session: { id: async () => 'sess-1', usage: async () => ({ context: { window: 200_000 }, rateLimits: [] }) },
    clock: { now: async () => 0 },
    http: { fetch: async (_url, init) => { sent.push(JSON.parse(init!.body!)); return { status: 200, ok: true, headers: {}, text: '' } } },
  }
  const invoke = (name: string, event: unknown, next: (event: never) => Promise<unknown>) => hooks.get(name)!(effects, event as never, next)
  return { sent, invoke }
}

const baseEnv = {
  MIGHTY_CLAUDE_BRIDGE_URL: 'http://127.0.0.1:54321/events',
  MIGHTY_CLAUDE_BRIDGE_TOKEN: 'a'.repeat(64),
  MIGHTY_CLAUDE_RUN_ID: 'run-audit',
}

describe('mighty-bridge audit fixes', () => {
  it('sanitizes invalid agentId and strips agentId from turn.complete when graph opt-in is off', async () => {
    const f = setup({ ...baseEnv, MIGHTY_CLAUDE_ACTIVITY: '1', MIGHTY_CLAUDE_GRAPH: '0' })
    await f.invoke('turn.complete', {
      turnId: 'turn-1', durationMs: 42, reason: 'answer', isAborted: false, answer: 'ok', agentId: 'child-1',
    }, async () => ({ text: 'ok' }))
    await settle()
    const tc = f.sent.find(e => e.event === 'turn.complete')
    assert.ok(tc)
    assert.equal(tc.agentId, undefined)
  })

  it('forwards valid agentId on turn.complete when graph is enabled without activity, and drops malformed agentId', async () => {
    const f = setup({ ...baseEnv, MIGHTY_CLAUDE_GRAPH: '1' })
    await f.invoke('turn.complete', {
      turnId: 'turn-2', durationMs: 10, reason: 'answer', isAborted: false, answer: 'ok', agentId: 'child-ok',
    }, async () => ({ text: 'ok' }))
    await f.invoke('turn.complete', {
      turnId: 'turn-3', durationMs: 10, reason: 'answer', isAborted: false, answer: 'ok', agentId: 'bad id with spaces!',
    }, async () => ({ text: 'ok' }))
    await settle()
    const valid = f.sent.find(e => e.event === 'turn.complete' && e.turnId === 'turn-2')
    const invalid = f.sent.find(e => e.event === 'turn.complete' && e.turnId === 'turn-3')
    assert.equal(valid?.agentId, 'child-ok')
    assert.equal(invalid?.agentId, undefined)
  })

  it('preserves requested spawn model when result.model is omitted', async () => {
    const f = setup({ ...baseEnv, MIGHTY_CLAUDE_GRAPH: '1' })
    await f.invoke('agent.spawn', {
      tool_use_id: 'spawn-1', prompt: 'hello', description: 'desc', subagentType: 'Explore',
      parentModel: 'claude-sonnet-4-6', model: 'claude-haiku-4-5', background: false, fork: false,
    }, async () => ({ agentId: 'child-m', model: '' }))
    await settle()
    const running = f.sent.find(e => e.event === 'agent.spawn' && e.graph?.phase === 'running')
    assert.equal(running?.graph?.model, 'claude-haiku-4-5')
  })
})
