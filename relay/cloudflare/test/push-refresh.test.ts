/** MC-539: a token the phone replaces while a send with the old one is out. The object runs on Node's own SQLite. */

import { createHash } from 'node:crypto';
import type { SQLInputValue } from 'node:sqlite';

import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { PushSender, PushSendResult } from '../../src/fcm-core.ts';

const fcm = vi.hoisted(() => ({ answer: async (): Promise<PushSendResult> => ({ kind: 'sent' }) }));

vi.mock('cloudflare:workers', () => ({ DurableObject: class DurableObject {} }));
vi.mock('../src/fcm.ts', () => ({
  workerFcmSender: (): PushSender => ({ send: () => fcm.answer(), sendLiveActivity: () => fcm.answer() }),
}));

import { PushStore } from '../src/push.ts';

const sha256Hex = (value: string): string => createHash('sha256').update(value, 'utf8').digest('hex');
const hostToken = sha256Hex('refresh-host');
const serverId = sha256Hex(hostToken);
const OLD = { fcmToken: `old-${'a'.repeat(30)}`, liveActivityToken: 'ab'.repeat(40) };
const NEW = { fcmToken: `new-${'b'.repeat(30)}`, liveActivityToken: 'cd'.repeat(40) };

/** The object's SQL storage on an in-memory database (vite cannot import `node:sqlite` by name). */
function storage(): SqlStorage {
  const db = new (process.getBuiltinModule('node:sqlite').DatabaseSync)(':memory:');
  const exec = (query: string, ...values: unknown[]) => {
    const rows = db.prepare(query).all(...(values as SQLInputValue[]));
    return { toArray: () => rows, one: () => rows[0] };
  };
  return { exec } as unknown as SqlStorage;
}

let store: PushStore;
beforeEach(() => {
  store = new PushStore({ storage: { sql: storage() } } as unknown as DurableObjectState, {} as never);
  fcm.answer = async () => ({ kind: 'sent' });
});

const call = (method: string, path: string, bearer: string, body: unknown) =>
  store.fetch(new Request(`https://relay.invalid/push/v1/${path}`, { method, headers: { authorization: `Bearer ${bearer}` }, body: JSON.stringify(body) }));
const send = (handle: string) => call('POST', 'send', hostToken, { serverId, handle, payload: 'A'.repeat(100) });
const live = (handle: string) =>
  call('POST', 'live', hostToken, { serverId, handle, payload: 'A'.repeat(100), event: 'update', timestamp: 1_760_000_000, priority: 5 });

async function register(): Promise<{ handle: string; secret: string }> {
  const res = await call('POST', 'handles', '', OLD);
  expect(res.status).toBe(201);
  return (await res.json()) as { handle: string; secret: string };
}

describe.each([
  { route: 'send', post: send, gone: 404 },
  { route: 'live', post: live, gone: 409 },
])('/push/v1/$route with a token FCM calls gone', ({ post, gone }) => {
  it('forgets the token it sent with', async () => {
    const { handle } = await register();
    fcm.answer = async () => ({ kind: 'invalid-token' });
    expect((await post(handle)).status).toBe(410);
    fcm.answer = async () => ({ kind: 'sent' });
    expect((await post(handle)).status).toBe(gone);
  });

  it('keeps the one the phone gave while the send was out, and asks the host to try again', async () => {
    const { handle, secret } = await register();
    fcm.answer = async () => {
      expect((await call('PUT', `handles/${handle}`, secret, NEW)).status).toBe(204);
      return { kind: 'invalid-token' };
    };
    const res = await post(handle);
    expect(res.status).toBe(502);
    expect(res.headers.get('retry-after')).toBe('1');
    fcm.answer = async () => ({ kind: 'sent' });
    expect((await post(handle)).status).toBe(202);
  });
});

it('keeps the Live Activity token when the phone replaced only its FCM token while a live send was out (MC-548)', async () => {
  const { handle, secret } = await register();
  fcm.answer = async () => {
    expect((await call('PUT', `handles/${handle}`, secret, { ...OLD, fcmToken: NEW.fcmToken })).status).toBe(204);
    return { kind: 'invalid-token' };
  };
  expect((await live(handle)).status).toBe(502);
  fcm.answer = async () => ({ kind: 'sent' });
  expect((await live(handle)).status).toBe(202);
});
