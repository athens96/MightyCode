import { createHash, generateKeyPairSync } from 'node:crypto';

import { afterEach, describe, expect, it } from 'vitest';

import { FcmHttpV1Sender, parseServiceAccount, type FetchLike, type PushSender, type PushSendOptions, type PushSendResult } from '../src/fcm.ts';
import { startRelay, type RelayHandle } from '../src/server.ts';

const sha256Hex = (value: string): string => createHash('sha256').update(value, 'utf8').digest('hex');

const { privateKey } = generateKeyPairSync('rsa', {
  modulusLength: 2048,
  privateKeyEncoding: { type: 'pkcs8', format: 'pem' },
  publicKeyEncoding: { type: 'spki', format: 'pem' },
});

const ACCOUNT_JSON = JSON.stringify({
  type: 'service_account',
  project_id: 'demo-project',
  client_email: 'relay@demo-project.iam.gserviceaccount.com',
  private_key: privateKey,
  token_uri: 'https://oauth2.googleapis.com/token',
});

class RecordingSender implements PushSender {
  readonly sent: Array<{ token: string; data: Readonly<Record<string, string>>; options?: PushSendOptions }> = [];
  async send(
    token: string,
    data: Readonly<Record<string, string>>,
    options?: PushSendOptions,
  ): Promise<PushSendResult> {
    this.sent.push({ token, data, ...(options === undefined ? {} : { options }) });
    return { kind: 'sent' };
  }
}

const relays: RelayHandle[] = [];
afterEach(async () => {
  for (const relay of relays.splice(0)) await relay.close();
});

describe('collapsible live progress pushes', () => {
  it('forwards valid opaque collapseKey with 300s TTL to FCM and rejects malformed keys', async () => {
    const sender = new RecordingSender();
    const handle = await startRelay({ host: '127.0.0.1', port: 0, logger: () => {}, pushSender: sender });
    relays.push(handle);
    const base = `http://127.0.0.1:${handle.port}`;

    const reg = await fetch(`${base}/push/v1/handles`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ fcmToken: 'fcm-token-aaaaaaaaaaaaaaaaaaaaaaaaaaaa' }),
    });
    const { handle: pushHandle } = (await reg.json()) as { handle: string };
    const hostToken = sha256Hex('host-collapse');
    const serverId = sha256Hex(hostToken);
    const payload = 'A'.repeat(100);

    const ok = await fetch(`${base}/push/v1/send`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', authorization: `Bearer ${hostToken}` },
      body: JSON.stringify({ serverId, handle: pushHandle, payload, collapseKey: 'lp_0123456789abcdef' }),
    });
    expect(ok.status).toBe(202);
    expect(sender.sent).toHaveLength(1);
    expect(sender.sent[0]?.options).toEqual({ collapseKey: 'lp_0123456789abcdef', ttlSecs: 300 });

    for (const bad of ['', 'has space', 'a'.repeat(65), 123, null]) {
      const rejected = await fetch(`${base}/push/v1/send`, {
        method: 'POST',
        headers: { 'content-type': 'application/json', authorization: `Bearer ${hostToken}` },
        body: JSON.stringify({ serverId, handle: pushHandle, payload, collapseKey: bad }),
      });
      expect(rejected.status).toBe(400);
    }
  });

  it('sets android.collapse_key and shorter TTL in FCM HTTP v1 payload when collapseKey is given', async () => {
    const bodies: Array<Record<string, unknown>> = [];
    const fetchMock: FetchLike = async (url, init) => {
      if (url.includes('oauth2')) {
        return {
          status: 200,
          headers: { get: () => null },
          text: async () => JSON.stringify({ access_token: 'ya29.test', expires_in: 3600 }),
        };
      }
      bodies.push(JSON.parse(init.body) as Record<string, unknown>);
      return { status: 200, headers: { get: () => null }, text: async () => JSON.stringify({ name: 'm/1' }) };
    };
    const sender = new FcmHttpV1Sender(parseServiceAccount(ACCOUNT_JSON), fetchMock, () => 1_000_000);
    await sender.send('tok', { v: '1', h: 'H', p: 'P' }, { collapseKey: 'lp_abcdef0123456789', ttlSecs: 300 });
    await sender.send('tok', { v: '1', h: 'H', p: 'P' });

    expect((bodies[0] as { message: { android: unknown } }).message.android).toEqual({
      priority: 'HIGH',
      ttl: '300s',
      collapse_key: 'lp_abcdef0123456789',
    });
    expect((bodies[1] as { message: { android: unknown } }).message.android).toEqual({
      priority: 'HIGH',
      ttl: '3600s',
    });
  });
});
