/**
 * The phone update Worker against the MC-271 contract (docs/phone-updates.md), called directly with a
 * fake R2 binding: no network, no wrangler dev.
 */

import { createSign, createVerify, generateKeyPairSync } from 'node:crypto';

import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from 'vitest';

import worker, { isSignatureHeader, type Env } from '../src/worker.ts';

// The real binding fits the interface the Worker declares (a type error here means it no longer does).
export type R2BindingFits = R2Bucket extends Env['UPDATES'] ? true : never;
const r2BindingFits: R2BindingFits = true;
void r2BindingFits;

const RUNTIME ='a'.repeat(8) + '0123456789abcdef0123456789abcdef';
const KEY = `mightycode/phone/android/${RUNTIME}/update.json`;
const SIGNATURE = 'sig="c2lnbmF0dXJl+/A=", keyid="main", alg="rsa-v1_5-sha256"';
const FATAL = 'secret-crash-text-from-device';
const CLIENT_ID = 'private-client-id-1234';

/** A fake UPDATES binding: `get` answers from `objects` (or throws) and records every key asked. */
function bucket(objects: Record<string, string> = {}, fail = false) {
  const keys: string[] = [];
  const binding: Env['UPDATES'] = {
    async get(key: string) {
      keys.push(key);
      if (fail) throw new Error('r2 down: internal detail');
      const body = objects[key];
      return body === undefined ? null : { text: async () => body };
    },
  };
  return { env: { UPDATES: binding } satisfies Env, keys };
}

function manifestBody(runtime = RUNTIME): string {
  return JSON.stringify({
    assets: [],
    createdAt: '2026-12-08T01:02:03.456Z',
    extra: { expoClient: { name: 'Mighty Code', version: '0.7.4' }, mighty: { commit: 'f'.repeat(40), version: '0.7.4' } },
    id: '6f1c2b8e-3d4a-4f5b-9c6d-7e8f9a0b1c2d',
    launchAsset: { contentType: 'application/javascript', hash: 'abc', key: 'd'.repeat(64), url: 'https://example.invalid/a.hbc' },
    metadata: {},
    runtimeVersion: runtime,
  });
}

function envelope(fields: Record<string, unknown> = {}): string {
  return JSON.stringify({
    format: 'mighty-phone-update-v1',
    runtimeVersion: RUNTIME,
    signature: SIGNATURE,
    manifest: manifestBody(),
    ...fields,
  });
}

function request(headers: Record<string, string> = {}, init: { method?: string; path?: string } = {}): Request {
  return new Request(`https://mighty-phone-updates.example.workers.dev${init.path ?? '/android/manifest'}`, {
    method: init.method ?? 'GET',
    headers: {
      'expo-platform': 'android',
      'expo-protocol-version': '1',
      'expo-runtime-version': RUNTIME,
      'expo-expect-signature': 'sig, keyid="main", alg="rsa-v1_5-sha256"',
      accept: 'multipart/mixed,application/expo+json,application/json',
      'eas-client-id': CLIENT_ID,
      'expo-fatal-error': FATAL,
      ...headers,
    },
  });
}

async function call(req: Request, env: Env): Promise<Response> {
  return worker.fetch(req, env);
}

function expectProtocolHeaders(res: Response): void {
  expect(res.headers.get('expo-protocol-version')).toBe('1');
  expect(res.headers.get('expo-sfv-version')).toBe('0');
  expect(res.headers.get('cache-control')).toBe('private, max-age=0');
}

let logs: MockInstance[] = [];

beforeEach(() => {
  logs = [vi.spyOn(console, 'log').mockImplementation(() => {}), vi.spyOn(console, 'error').mockImplementation(() => {})];
});

afterEach(() => {
  // Request headers are untrusted or private: no log line may carry them.
  const written = logs.flatMap((spy) => spy.mock.calls.map((args) => args.map(String).join(' '))).join('\n');
  expect(written).not.toContain(FATAL);
  expect(written).not.toContain(CLIENT_ID);
  vi.restoreAllMocks();
});

describe('routes', () => {
  it('answers /healthz with ok', async () => {
    const { env, keys } = bucket();
    const res = await call(request({}, { path: '/healthz' }), env);
    expect(res.status).toBe(200);
    expect(await res.text()).toBe('ok');
    expect(keys).toEqual([]);
  });

  it('answers other paths with 404', async () => {
    const { env, keys } = bucket();
    for (const path of ['/', '/ios/manifest', '/android/manifest/', '/android', `/android/manifest/../${RUNTIME}`]) {
      const res = await call(request({}, { path }), env);
      // `/android/manifest/../x` normalises to `/android/x`, still not a route.
      expect(res.status, path).toBe(404);
    }
    expect(keys).toEqual([]);
  });

  it('answers methods other than GET with 405, HEAD included', async () => {
    const { env, keys } = bucket({ [KEY]: envelope() });
    for (const method of ['HEAD', 'POST', 'PUT', 'DELETE', 'OPTIONS']) {
      const res = await call(request({}, { method }), env);
      expect(res.status, method).toBe(405);
      expect(res.headers.get('allow')).toBe('GET');
      expect(res.headers.get('expo-signature')).toBeNull();
    }
    expect((await call(request({}, { method: 'POST', path: '/healthz' }), env)).status).toBe(405);
    expect(keys).toEqual([]);
  });
});

describe('request headers', () => {
  const cases: Array<[string, Record<string, string>, RegExp]> = [
    ['missing platform', { 'expo-platform': '' }, /expo-platform/],
    ['ios platform', { 'expo-platform': 'ios' }, /expo-platform/],
    ['Android platform', { 'expo-platform': 'Android' }, /expo-platform/],
    ['missing protocol', { 'expo-protocol-version': '' }, /expo-protocol-version/],
    ['protocol 0', { 'expo-protocol-version': '0' }, /expo-protocol-version/],
    ['protocol 2', { 'expo-protocol-version': '2' }, /expo-protocol-version/],
    ['missing runtime', { 'expo-runtime-version': '' }, /expo-runtime-version/],
    ['path traversal runtime', { 'expo-runtime-version': '../x' }, /expo-runtime-version/],
    ['traversal padded to 40', { 'expo-runtime-version': '../' + 'a'.repeat(37) }, /expo-runtime-version/],
    ['uppercase hex', { 'expo-runtime-version': RUNTIME.toUpperCase() }, /expo-runtime-version/],
    ['39 chars', { 'expo-runtime-version': RUNTIME.slice(1) }, /expo-runtime-version/],
    ['41 chars', { 'expo-runtime-version': RUNTIME + 'a' }, /expo-runtime-version/],
    ['non-hex', { 'expo-runtime-version': 'g' + RUNTIME.slice(1) }, /expo-runtime-version/],
    ['policy string', { 'expo-runtime-version': '1.0.0' }, /expo-runtime-version/],
  ];

  for (const [name, headers, reason] of cases) {
    it(`answers 400 for ${name} without touching R2`, async () => {
      const { env, keys } = bucket({ [KEY]: envelope() });
      const res = await call(request(headers), env);
      expect(res.status).toBe(400);
      expect(res.headers.get('content-type')).toBe('text/plain; charset=utf-8');
      expect(await res.text()).toMatch(reason);
      expect(keys).toEqual([]);
    });
  }

  it('answers 400 when the platform header is absent altogether', async () => {
    const { env } = bucket();
    const req = request();
    req.headers.delete('expo-platform');
    expect((await call(req, env)).status).toBe(400);
  });
});

describe('manifest', () => {
  it('answers 204 with the protocol headers and no body when no update is stored', async () => {
    const { env, keys } = bucket();
    const res = await call(request(), env);
    expect(res.status).toBe(204);
    expectProtocolHeaders(res);
    expect(res.headers.get('expo-signature')).toBeNull();
    expect(await res.text()).toBe('');
    expect(keys).toEqual([KEY]);
  });

  it('asks R2 for exactly mightycode/phone/android/<runtime>/update.json', async () => {
    const { env, keys } = bucket();
    const other = '0123456789abcdef0123456789abcdef01234567';
    await call(request({ 'expo-runtime-version': other }), env);
    expect(keys).toEqual([`mightycode/phone/android/${other}/update.json`]);
  });

  it('serves the stored manifest byte for byte with its signature', async () => {
    const body = manifestBody();
    const { env, keys } = bucket({ [KEY]: envelope({ manifest: body }) });
    const res = await call(request(), env);
    expect(res.status).toBe(200);
    expectProtocolHeaders(res);
    expect(res.headers.get('content-type')).toBe('application/json; charset=utf-8');
    expect(res.headers.get('expo-signature')).toBe(SIGNATURE);
    expect(Buffer.from(await res.arrayBuffer()).equals(Buffer.from(body, 'utf8'))).toBe(true);
    expect(keys).toEqual([KEY]);
  });

  it('keeps the manifest string as stored, whitespace included', async () => {
    const body = JSON.stringify(JSON.parse(manifestBody()), null, 2) + '\n';
    const { env } = bucket({ [KEY]: envelope({ manifest: body }) });
    const res = await call(request(), env);
    expect(res.status).toBe(200);
    expect(await res.text()).toBe(body);
  });

  const broken: Array<[string, string]> = [
    ['broken JSON', '{"format": "mighty-phone-update-v1",'],
    ['an array', '[]'],
    ['null', 'null'],
    ['a wrong format', envelope({ format: 'mighty-phone-update-v2' })],
    ['a missing format', envelope({ format: undefined })],
    ['an envelope runtime mismatch', envelope({ runtimeVersion: 'b'.repeat(40) })],
    ['a missing envelope runtime', envelope({ runtimeVersion: undefined })],
    ['a manifest runtime mismatch', envelope({ manifest: manifestBody('b'.repeat(40)) })],
    ['a manifest without runtime', envelope({ manifest: '{"id":"x"}' })],
    ['a manifest that is not JSON', envelope({ manifest: '{"runtimeVersion":' })],
    ['a manifest that is an object, not a string', envelope({ manifest: JSON.parse(manifestBody()) })],
    ['an empty manifest', envelope({ manifest: '' })],
    ['a missing manifest', envelope({ manifest: undefined })],
    ['a missing signature', envelope({ signature: undefined })],
    ['a signature that is not a string', envelope({ signature: { sig: 'abc' } })],
    ['a bare signature', envelope({ signature: 'c2lnbmF0dXJl' })],
    ['a signature with another keyid', envelope({ signature: 'sig="c2ln", keyid="root", alg="rsa-v1_5-sha256"' })],
    ['a signature without keyid', envelope({ signature: 'sig="c2ln", alg="rsa-v1_5-sha256"' })],
    ['a signature with another alg', envelope({ signature: 'sig="c2ln", keyid="main", alg="ecdsa"' })],
    ['a signature that is not base64', envelope({ signature: 'sig="not base64!", keyid="main"' })],
    ['a signature with a line break', envelope({ signature: 'sig="c2ln", keyid="main"\r\nx-evil: 1' })],
  ];

  for (const [name, stored] of broken) {
    it(`answers 500 for ${name}`, async () => {
      const { env } = bucket({ [KEY]: stored });
      const res = await call(request(), env);
      expect(res.status).toBe(500);
      expect(res.headers.get('expo-signature')).toBeNull();
      expect(await res.text()).toBe('stored update is invalid\n');
    });
  }

  it('answers 503 without detail when R2 throws', async () => {
    const { env, keys } = bucket({}, true);
    const res = await call(request(), env);
    expect(res.status).toBe(503);
    const body = await res.text();
    expect(body).toBe('update store unavailable\n');
    expect(body).not.toContain('internal detail');
    expect(keys).toEqual([KEY]);
  });

  it('answers 503 when reading the object body throws', async () => {
    const env: Env = {
      UPDATES: {
        async get() {
          return {
            text: async () => {
              throw new Error('stream broke');
            },
          };
        },
      },
    };
    expect((await call(request(), env)).status).toBe(503);
  });

  it('logs only the outcome and the runtime', async () => {
    const { env } = bucket({ [KEY]: envelope() });
    await call(request(), env);
    const lines = logs[0]!.mock.calls.map((args) => JSON.parse(String(args[0])) as Record<string, unknown>);
    expect(lines).toEqual([{ outcome: 'update', runtime: RUNTIME }]);
  });
});

describe('isSignatureHeader', () => {
  it('accepts the dictionary expo-updates expects, in any member order', () => {
    expect(isSignatureHeader(SIGNATURE)).toBe(true);
    expect(isSignatureHeader('keyid="main", sig="c2ln"')).toBe(true);
    expect(isSignatureHeader('sig="c2ln",keyid="main",alg="rsa-v1_5-sha256"')).toBe(true);
  });

  it('refuses duplicates, tokens and empty values', () => {
    expect(isSignatureHeader('sig="c2ln", sig="c2ln", keyid="main"')).toBe(false);
    expect(isSignatureHeader('sig=c2ln, keyid="main"')).toBe(false);
    expect(isSignatureHeader('sig="", keyid="main"')).toBe(false);
    expect(isSignatureHeader('')).toBe(false);
  });

  it('refuses text a response header cannot carry (control and non-ASCII characters)', () => {
    expect(isSignatureHeader('sig="c2ln",\nkeyid="main"')).toBe(false);
    expect(isSignatureHeader('sig="c2ln",\tkeyid="main"')).toBe(false);
    expect(isSignatureHeader('sig="c2ln", keyid="main", alg="rsa-v1_5-sha256\r"')).toBe(false);
    expect(isSignatureHeader('sig="c2ln", keyid="main", x="\u00e9"')).toBe(false);
    expect(isSignatureHeader('sig="c2ln", keyid="main", x="\u4e00"')).toBe(false);
  });
});

describe('end to end', () => {
  it('serves a body whose expo-signature verifies with the public key, as the app checks it', async () => {
    const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
    // The release pipeline's manifest: compact, keys sorted, pure ASCII.
    const body = manifestBody();
    const sig = createSign('sha256').update(Buffer.from(body, 'utf8')).sign(privateKey, 'base64');
    const signature = `sig="${sig}", keyid="main", alg="rsa-v1_5-sha256"`;
    const stored = JSON.stringify({ format: 'mighty-phone-update-v1', runtimeVersion: RUNTIME, signature, manifest: body });

    const { env } = bucket({ [KEY]: stored });
    const res = await call(request(), env);
    expect(res.status).toBe(200);

    // The app: SHA256withRSA over the body's UTF-8 bytes, `sig` read from the SFV dictionary.
    const served = await res.text();
    const header = res.headers.get('expo-signature') ?? '';
    const parsed = /(?:^|,\s*)sig="([^"]*)"/.exec(header)?.[1];
    expect(/(?:^|,\s*)keyid="main"/.test(header)).toBe(true);
    expect(parsed).toBe(sig);
    const verified = createVerify('sha256')
      .update(Buffer.from(served, 'utf8'))
      .verify(publicKey, parsed ?? '', 'base64');
    expect(verified).toBe(true);
    expect((JSON.parse(served) as { runtimeVersion: string }).runtimeVersion).toBe(RUNTIME);

    // A body altered by one byte no longer verifies.
    const tampered = served.replace('0.7.4', '0.7.5');
    expect(createVerify('sha256').update(Buffer.from(tampered, 'utf8')).verify(publicKey, parsed ?? '', 'base64')).toBe(false);
  });
});
