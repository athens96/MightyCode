import { createHash } from 'node:crypto';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterAll, describe, expect, it } from 'vitest';

import { removeState, startWorker, type LocalWorker } from './harness.ts';

const sha256Hex = (value: string): string => createHash('sha256').update(value, 'utf8').digest('hex');

const SERVICE_ACCOUNT = JSON.stringify({
  project_id: 'demo-project',
  client_email: 'sender@example.invalid',
  private_key: '-----BEGIN PRIVATE KEY-----\ninvalid\n-----END PRIVATE KEY-----\n',
  token_uri: 'https://oauth2.googleapis.com/token',
});

const states: string[] = [];
const workers: LocalWorker[] = [];

afterAll(async () => {
  for (const worker of workers) await worker.stop();
  for (const state of states) removeState(state);
});

describe('cloudflare push collapseKey validation', () => {
  it('accepts valid opaque collapseKey on /push/v1/send and rejects malformed keys with 400', async () => {
    const state = mkdtempSync(join(tmpdir(), 'mighty-relay-cf-collapse-'));
    states.push(state);
    const worker = await startWorker(state, { FCM_SERVICE_ACCOUNT: SERVICE_ACCOUNT });
    workers.push(worker);

    const baseUrl = `http://${worker.base}`;
    const reg = await fetch(`${baseUrl}/push/v1/handles`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ fcmToken: 'fcm-token-aaaaaaaaaaaaaaaaaaaaaaaaaaaa' }),
    });
    expect(reg.status).toBe(201);
    const { handle } = (await reg.json()) as { handle: string };

    const hostToken = sha256Hex('cf-collapse-host');
    const serverId = sha256Hex(hostToken);
    const payload = 'A'.repeat(100);

    // Valid opaque collapseKey passes validation and proceeds to FCM send (502 from dummy key).
    const valid = await fetch(`${baseUrl}/push/v1/send`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', authorization: `Bearer ${hostToken}` },
      body: JSON.stringify({ serverId, handle, payload, collapseKey: 'lp_0123456789abcdef' }),
    });
    expect(valid.status).toBe(502);

    // Malformed collapseKey values are rejected before reaching FCM.
    for (const bad of ['', 'bad key', 'a'.repeat(65), 123, null]) {
      const rejected = await fetch(`${baseUrl}/push/v1/send`, {
        method: 'POST',
        headers: { 'content-type': 'application/json', authorization: `Bearer ${hostToken}` },
        body: JSON.stringify({ serverId, handle, payload, collapseKey: bad }),
      });
      expect(rejected.status).toBe(400);
    }
  });
});
