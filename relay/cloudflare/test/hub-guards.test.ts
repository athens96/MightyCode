/** The Hub's guards on who may join a connection and what may pass it, driven in Node with the harness's sockets. */

import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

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

import { Hub, HUB_HEADERS } from '../src/hub.ts';
import { sha256HexSync } from '../src/identity.ts';
import worker, { resetWsUpgradeLimiter, type Env } from '../src/worker.ts';
import { installWorkersGlobals, MockDurableObjectState, type MockWebSocket } from './harness.ts';

const TOKEN = 'a'.repeat(64);
const SERVER_ID = sha256HexSync(TOKEN);
const CONNECTION = 'conn-guard-01';
const MAX_PAYLOAD = 64;

let restore: () => void;
let hub: Hub;

beforeAll(() => {
  restore = installWorkersGlobals();
  vi.spyOn(console, 'log').mockImplementation(() => {});
});
afterAll(() => {
  restore();
  vi.restoreAllMocks();
});
beforeEach(() => {
  hub = new Hub(new MockDurableObjectState() as unknown as DurableObjectState, { RELAY_MAX_PAYLOAD: String(MAX_PAYLOAD) });
});

/** The relay's end of a new socket. */
async function join(kind: 'control' | 'client-data' | 'host-data', auth: 'query' | 'frame' = 'query'): Promise<MockWebSocket> {
  const headers = {
    [HUB_HEADERS.kind]: kind,
    [HUB_HEADERS.serverId]: SERVER_ID,
    [HUB_HEADERS.connectionId]: kind === 'control' ? '' : CONNECTION,
    [HUB_HEADERS.ip]: '198.51.100.1',
    [HUB_HEADERS.auth]: auth,
  };
  const res = await hub.fetch(new Request('https://hub.invalid/ws', { headers }));
  return (res as unknown as { webSocket: MockWebSocket }).webSocket.peer!;
}
const says = (ws: MockWebSocket, message: string | ArrayBuffer) => hub.webSocketMessage(ws as unknown as WebSocket, message);

describe('a connection in the Hub', () => {
  it('refuses a second client and a second host half, and pipes on between the first two', async () => {
    await join('control');
    const client = await join('client-data');
    expect((await join('client-data')).closed?.code).toBe(4400);
    const host = await join('host-data');
    expect((await join('host-data')).closed?.code).toBe(4404);
    await says(client, 'to-host');
    await says(host, 'to-client');
    expect(host.sent).toEqual(['to-host']);
    expect(client.sent).toEqual(['to-client']);
  });

  it('closes 1009 on a frame over the limit, both halves of the pair, and forwards none of it', async () => {
    const control = await join('control');
    const client = await join('client-data');
    const host = await join('host-data');
    await says(client, new ArrayBuffer(MAX_PAYLOAD));
    expect(host.sent).toHaveLength(1);
    await says(client, new ArrayBuffer(MAX_PAYLOAD + 1));
    expect(host.sent).toHaveLength(1);
    expect([client.closed?.code, host.closed?.code]).toEqual([1009, 1009]);
    expect(control.closed).toBeNull();
    // Counted in bytes: 한 is three of them.
    await says(control, '한'.repeat(MAX_PAYLOAD / 2));
    expect(control.closed?.code).toBe(1009);
  });

  it('takes no host-auth frame over 512 characters', async () => {
    const frame = JSON.stringify({ type: 'host-auth', hostToken: TOKEN });
    const long = await join('control', 'frame');
    await says(long, frame.padEnd(513));
    expect(long.closed?.code).toBe(4401);
    const good = await join('control', 'frame');
    await says(good, frame.padEnd(512));
    expect(good.closed).toBeNull();
  });
});

describe('what the Worker hands the Hub', () => {
  it('names the socket itself, whatever x-mighty-relay headers the client sent, and keeps the token from the URL', async () => {
    resetWsUpgradeLimiter();
    const requests: Request[] = [];
    const fetchHub = async (request: Request) => {
      requests.push(request);
      return new Response('ok');
    };
    const env = { HUB: { idFromName: (name: string) => name, get: () => ({ fetch: fetchHub }) } } as unknown as Env;
    const open = (query: Record<string, string>) =>
      worker.fetch(
        new Request(`https://relay.invalid/ws?${new URLSearchParams({ v: '1', serverId: SERVER_ID, ...query })}`, {
          headers: {
            upgrade: 'websocket',
            'cf-connecting-ip': '198.51.100.7',
            [HUB_HEADERS.kind]: 'control',
            [HUB_HEADERS.serverId]: 'f'.repeat(64),
            [HUB_HEADERS.connectionId]: 'conn-forged-1',
            [HUB_HEADERS.ip]: '203.0.113.9',
            [HUB_HEADERS.auth]: 'query',
          },
        }),
        env,
      );
    await open({ role: 'client', connectionId: CONNECTION });
    await open({ role: 'server' });
    await open({ role: 'server', hostToken: TOKEN });
    const seen = requests.map(({ headers }) => [HUB_HEADERS.kind, HUB_HEADERS.serverId, HUB_HEADERS.connectionId, HUB_HEADERS.ip, HUB_HEADERS.auth].map((name) => headers.get(name)));
    expect(seen).toEqual([
      ['client-data', SERVER_ID, CONNECTION, '198.51.100.7', 'query'],
      ['control', SERVER_ID, '', '198.51.100.7', 'frame'],
      ['control', SERVER_ID, '', '198.51.100.7', 'query'],
    ]);
    expect(requests.every((request) => new URL(request.url).search === '')).toBe(true);
  });
});
