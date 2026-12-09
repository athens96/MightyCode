/**
 * MC-287: Live Activity updates through the relay. The phone gives its handle an ActivityKit token, the host sends its sealed
 * board to `/push/v1/live`, and the relay sends FCM HTTP v1 a `liveactivity` message whose `content-state` carries only the
 * envelope (the relay reads no task).
 */
import { createHash } from 'node:crypto';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterAll, describe, expect, it } from 'vitest';

import { FcmHttpV1Core, type FetchLike } from '../../src/fcm-core.ts';
import { removeState, startWorker, type LocalWorker } from './harness.ts';

const sha256Hex = (value: string): string => createHash('sha256').update(value, 'utf8').digest('hex');

const SERVICE_ACCOUNT = JSON.stringify({
  project_id: 'demo-project',
  client_email: 'sender@example.invalid',
  private_key: '-----BEGIN PRIVATE KEY-----\ninvalid\n-----END PRIVATE KEY-----\n',
  token_uri: 'https://oauth2.googleapis.com/token',
});

const LIVE_TOKEN = 'ab'.repeat(40);

describe('FCM HTTP v1 Live Activity message', () => {
  function core(answers: Array<{ status: number; body: unknown }>, bodies: unknown[]): FcmHttpV1Core {
    const fetchImpl: FetchLike = async (url, init) => {
      if (url.includes('messages:send')) bodies.push(JSON.parse(init.body));
      const next = url.includes('oauth2') ? { status: 200, body: { access_token: 'ya29.test', expires_in: 3600 } } : answers.shift();
      if (next === undefined) throw new Error('unexpected fetch');
      return { status: next.status, headers: { get: () => null }, text: async () => JSON.stringify(next.body) };
    };
    return new FcmHttpV1Core(
      { projectId: 'demo-project', clientEmail: 'a@b', privateKey: 'PRIVATE KEY', tokenUri: 'https://oauth2.googleapis.com/token' },
      async () => 'signature',
      fetchImpl,
    );
  }

  it('names the activity token, the liveactivity push type and topic, and puts the state in aps', async () => {
    const bodies: unknown[] = [];
    const sender = core([{ status: 200, body: {} }], bodies);
    const result = await sender.sendLiveActivity('fcm-token', LIVE_TOKEN, {
      contentState: { tasks: [], summary: '', more: 0, moreLine: '', sealed: 'AQID' },
      event: 'update',
      timestamp: 1_760_000_000,
      staleDate: 1_760_000_600,
      priority: 5,
      topic: 'xyz.woorizip.mightycode.push-type.liveactivity',
    });
    expect(result).toEqual({ kind: 'sent' });
    expect(bodies[0]).toEqual({
      message: {
        token: 'fcm-token',
        apns: {
          live_activity_token: LIVE_TOKEN,
          headers: {
            'apns-priority': '5',
            'apns-push-type': 'liveactivity',
            'apns-topic': 'xyz.woorizip.mightycode.push-type.liveactivity',
          },
          payload: {
            aps: {
              timestamp: 1_760_000_000,
              event: 'update',
              'content-state': { tasks: [], summary: '', more: 0, moreLine: '', sealed: 'AQID' },
              'stale-date': 1_760_000_600,
            },
          },
        },
      },
    });
  });

  it('reads a gone activity token as invalid-token', async () => {
    const sender = core([{ status: 404, body: { error: { status: 'NOT_FOUND', details: [{ errorCode: 'UNREGISTERED' }] } } }], []);
    const result = await sender.sendLiveActivity('fcm-token', LIVE_TOKEN, {
      contentState: {},
      event: 'end',
      timestamp: 1,
      dismissalDate: 2,
      priority: 10,
      topic: 't.push-type.liveactivity',
    });
    expect(result).toEqual({ kind: 'invalid-token' });
  });
});

const states: string[] = [];
const workers: LocalWorker[] = [];

afterAll(async () => {
  for (const worker of workers) await worker.stop();
  for (const state of states) removeState(state);
});

describe('cloudflare /push/v1/live', () => {
  it('keeps the activity token per handle and checks the update before it goes to FCM', async () => {
    const state = mkdtempSync(join(tmpdir(), 'mighty-relay-cf-live-'));
    states.push(state);
    const worker = await startWorker(state, { FCM_SERVICE_ACCOUNT: SERVICE_ACCOUNT });
    workers.push(worker);
    const base = `http://${worker.base}`;
    const json = (body: unknown, auth?: string) => ({
      method: 'POST',
      headers: { 'content-type': 'application/json', ...(auth === undefined ? {} : { authorization: `Bearer ${auth}` }) },
      body: JSON.stringify(body),
    });

    expect((await fetch(`${base}/push/v1/handles`, json({ fcmToken: 'fcm-token-bbbbbbbbbbbbbbbbbbbbbbbb', liveActivityToken: 'not hex' }))).status).toBe(400);
    const reg = await fetch(`${base}/push/v1/handles`, json({ fcmToken: 'fcm-token-aaaaaaaaaaaaaaaaaaaaaaaaaaaa' }));
    expect(reg.status).toBe(201);
    const { handle, secret } = (await reg.json()) as { handle: string; secret: string };

    const hostToken = sha256Hex('cf-live-host');
    const serverId = sha256Hex(hostToken);
    const update = { serverId, handle, payload: 'A'.repeat(200), event: 'update', timestamp: 1_760_000_000, priority: 5 };

    // No token yet: the host is told, and turns the phone off until it registers again.
    const none = await fetch(`${base}/push/v1/live`, json(update, hostToken));
    expect(none.status).toBe(409);
    expect(await none.json()).toEqual({ error: 'no-live-activity' });

    const put = (body: unknown) =>
      fetch(`${base}/push/v1/handles/${handle}`, {
        method: 'PUT',
        headers: { 'content-type': 'application/json', authorization: `Bearer ${secret}` },
        body: JSON.stringify(body),
      });
    expect((await put({ fcmToken: 'fcm-token-aaaaaaaaaaaaaaaaaaaaaaaaaaaa', liveActivityToken: 'xyz' })).status).toBe(400);
    expect((await put({ fcmToken: 'fcm-token-aaaaaaaaaaaaaaaaaaaaaaaaaaaa', liveActivityToken: LIVE_TOKEN })).status).toBe(204);

    // A malformed update never reaches FCM.
    for (const bad of [
      { ...update, payload: 'not base64url!' },
      { ...update, payload: 'A'.repeat(3401) },
      { ...update, event: 'start' },
      { ...update, priority: 1 },
      { ...update, timestamp: -1 },
      { ...update, staleDate: 'soon' },
    ]) {
      expect((await fetch(`${base}/push/v1/live`, json(bad, hostToken))).status).toBe(400);
    }
    expect((await fetch(`${base}/push/v1/live`, json(update))).status).toBe(401);
    // A good one goes to FCM (the test key cannot sign, so FCM is unreachable: 502).
    expect((await fetch(`${base}/push/v1/live`, json({ ...update, staleDate: 1_760_000_600 }, hostToken))).status).toBe(502);
    // Another host may not update the phone's activity once the handle is bound.
    const other = sha256Hex('cf-live-other');
    expect((await fetch(`${base}/push/v1/live`, json({ ...update, serverId: sha256Hex(other) }, other))).status).toBe(403);

    // An older phone's PUT (no token named) keeps the token; null forgets it.
    expect((await put({ fcmToken: 'fcm-token-aaaaaaaaaaaaaaaaaaaaaaaaaaaa' })).status).toBe(204);
    expect((await fetch(`${base}/push/v1/live`, json(update, hostToken))).status).toBe(502);
    expect((await put({ fcmToken: 'fcm-token-aaaaaaaaaaaaaaaaaaaaaaaaaaaa', liveActivityToken: null })).status).toBe(204);
    expect((await fetch(`${base}/push/v1/live`, json(update, hostToken))).status).toBe(409);
  });
});
