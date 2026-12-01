import { createHash } from 'node:crypto';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('cloudflare:workers', () => ({
  DurableObject: class DurableObject<E = unknown> {
    protected ctx: DurableObjectState;
    protected env: E;
    constructor(ctx: DurableObjectState, env: E) {
      this.ctx = ctx;
      this.env = env;
    }
  },
}));

import { Hub, HUB_HEADERS, type HubEnv } from '../src/hub.ts';
import { installWorkersGlobals, MockDurableObjectState, type MockWebSocket } from './harness.ts';

const sha256Hex = (value: string): string => createHash('sha256').update(value, 'utf8').digest('hex');

function identity(label: string): { serverId: string; hostToken: string } {
  const hostToken = sha256Hex(`host-secret:${label}`);
  return { serverId: sha256Hex(hostToken), hostToken };
}

describe('Hub alarm synchronization hardening', () => {
  let restoreGlobals: (() => void) | undefined;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-12-01T00:00:00.000Z'));
    restoreGlobals = installWorkersGlobals();
  });

  afterEach(() => {
    restoreGlobals?.();
    restoreGlobals = undefined;
    vi.useRealTimers();
  });

  async function openSocket(hub: Hub, headers: Record<string, string>): Promise<MockWebSocket> {
    const res = (await hub.fetch(new Request('https://hub.invalid/ws', { method: 'GET', headers }))) as Response & {
      webSocket: MockWebSocket | null;
    };
    expect(res.status).toBe(101);
    const server = res.webSocket?.peer;
    if (!server) throw new Error('expected server WebSocket from Hub.fetch');
    return server;
  }

  it('re-arms an unexpired hello deadline inside alarm() even if getAlarm() still reports the firing time', async () => {
    const { serverId } = identity('early-alarm-rearm');
    const ctx = new MockDurableObjectState();
    const env: HubEnv = { RELAY_HELLO_TIMEOUT_MS: '1500', RELAY_ATTACH_TIMEOUT_MS: '2000' };
    const hub = new Hub(ctx as unknown as DurableObjectState, env);

    await openSocket(hub, {
      [HUB_HEADERS.kind]: 'control',
      [HUB_HEADERS.serverId]: serverId,
      [HUB_HEADERS.ip]: '203.0.113.40',
      [HUB_HEADERS.auth]: 'query',
    });
    const start = Date.now();
    const clientWs = await openSocket(hub, {
      [HUB_HEADERS.kind]: 'client-data',
      [HUB_HEADERS.serverId]: serverId,
      [HUB_HEADERS.connectionId]: 'conn-early-1',
      [HUB_HEADERS.ip]: '198.51.100.40',
      [HUB_HEADERS.auth]: 'query',
    });
    const deadline = start + 1500;
    expect(ctx.storage.alarmTime).toBe(deadline);
    const callsBefore = ctx.storage.setAlarmCalls.length;

    // Simulate an alarm firing 1 ms early while the runtime's getAlarm() still returns `deadline`.
    vi.advanceTimersByTime(1499);
    await hub.alarm();
    expect(clientWs.closed).toBeNull();
    // Hub must explicitly call setAlarm(deadline) again so the runtime does not drop the alarm on return.
    expect(ctx.storage.setAlarmCalls.length).toBeGreaterThan(callsBefore);
    expect(ctx.storage.alarmTime).toBe(deadline);

    // Once the deadline arrives, the re-armed alarm closes the silent client 4408.
    vi.advanceTimersByTime(1);
    expect(await ctx.fireAlarm(hub)).toBe(true);
    expect(clientWs.closed).toEqual({ code: 4408, reason: 'hello timeout' });
  });

  it('serializes concurrent #syncAlarm calls so an earlier delete cannot erase a newer socket deadline', async () => {
    const { serverId } = identity('concurrent-alarm-sync');
    const ctx = new MockDurableObjectState();
    const env: HubEnv = { RELAY_HELLO_TIMEOUT_MS: '1500', RELAY_ATTACH_TIMEOUT_MS: '2000' };
    const hub = new Hub(ctx as unknown as DurableObjectState, env);

    await openSocket(hub, {
      [HUB_HEADERS.kind]: 'control',
      [HUB_HEADERS.serverId]: serverId,
      [HUB_HEADERS.ip]: '203.0.113.41',
      [HUB_HEADERS.auth]: 'query',
    });
    const talker = await openSocket(hub, {
      [HUB_HEADERS.kind]: 'client-data',
      [HUB_HEADERS.serverId]: serverId,
      [HUB_HEADERS.connectionId]: 'conn-race-talk',
      [HUB_HEADERS.ip]: '198.51.100.41',
      [HUB_HEADERS.auth]: 'query',
    });
    await openSocket(hub, {
      [HUB_HEADERS.kind]: 'host-data',
      [HUB_HEADERS.serverId]: serverId,
      [HUB_HEADERS.connectionId]: 'conn-race-talk',
      [HUB_HEADERS.ip]: '203.0.113.41',
      [HUB_HEADERS.auth]: 'query',
    });

    // Delay the first getAlarm() so a concurrent mute-client open arrives while talker's sync is in flight.
    let releaseFirstGetAlarm!: () => void;
    const gate = new Promise<void>((resolve) => { releaseFirstGetAlarm = resolve; });
    const origGetAlarm = ctx.storage.getAlarm.bind(ctx.storage);
    let inFlight = 0;
    let maxInFlight = 0;
    let first = true;
    ctx.storage.getAlarm = async () => {
      inFlight += 1;
      maxInFlight = Math.max(maxInFlight, inFlight);
      try {
        if (first) {
          first = false;
          await gate;
        }
        return await origGetAlarm();
      } finally {
        inFlight -= 1;
      }
    };

    const talkerHello = hub.webSocketMessage(talker as unknown as globalThis.WebSocket, 'hello');
    await Promise.resolve();
    const muteOpen = openSocket(hub, {
      [HUB_HEADERS.kind]: 'client-data',
      [HUB_HEADERS.serverId]: serverId,
      [HUB_HEADERS.connectionId]: 'conn-race-mute',
      [HUB_HEADERS.ip]: '198.51.100.42',
      [HUB_HEADERS.auth]: 'query',
    });

    releaseFirstGetAlarm();
    const [_, muteWs] = await Promise.all([talkerHello, muteOpen]);

    // Syncs must be strictly serialized (never overlapping) and keep mute's helloDeadline armed.
    expect(maxInFlight).toBe(1);
    expect(ctx.storage.alarmTime).toBe(Date.now() + 1500);
    vi.advanceTimersByTime(1500);
    expect(await ctx.fireAlarm(hub)).toBe(true);
    expect(muteWs.closed).toEqual({ code: 4408, reason: 'hello timeout' });
  });
});
