/**
 * Mighty Code phone update server (docs/phone-updates.md): the expo-updates protocol v1 endpoint the
 * phone app asks for over-the-air updates.
 *
 *   GET /android/manifest  -> 204 (no update) or 200 with the stored, already-signed manifest
 *   GET /healthz           -> 200 "ok"
 *
 * The Worker holds no key and signs nothing. The release pipeline writes one envelope per runtime to
 * R2 (`mightycode/phone/android/<runtime>/update.json`); the Worker checks it and serves its
 * `manifest` string byte for byte with its `signature` as `expo-signature`. The app verifies that
 * signature against the certificate it was built with, so a broken envelope is never served.
 *
 * Request headers are untrusted (`expo-fatal-error` is free text, `eas-client-id` identifies a
 * device): they are never logged. Logs carry at most the runtime and the outcome.
 */

/** The part of an R2 bucket the Worker uses; an R2Bucket binding satisfies it. */
export interface UpdatesBucket {
  get(key: string): Promise<{ text(): Promise<string> } | null>;
}

export interface Env {
  UPDATES: UpdatesBucket;
}

export const ENVELOPE_FORMAT = 'mighty-phone-update-v1';
export const MANIFEST_PATH = '/android/manifest';

const RUNTIME_PATTERN = /^[0-9a-f]{40}$/;

/** Headers on every 200 and 204 answer of the manifest endpoint. */
const PROTOCOL_HEADERS: Record<string, string> = {
  'expo-protocol-version': '1',
  'expo-sfv-version': '0',
  'cache-control': 'private, max-age=0',
};

/** The bucket key of a runtime's current update. The runtime must already match RUNTIME_PATTERN. */
export function updateKey(runtime: string): string {
  return `mightycode/phone/android/${runtime}/update.json`;
}

function text(status: number, body: string, extra: Record<string, string> = {}): Response {
  return new Response(body, {
    status,
    headers: { 'content-type': 'text/plain; charset=utf-8', 'cache-control': 'no-store', ...extra },
  });
}

function log(outcome: string, runtime?: string): void {
  console.log(JSON.stringify(runtime === undefined ? { outcome } : { outcome, runtime }));
}

const SFV_MEMBER = /^([a-z*][a-z0-9_.*-]*)="([^"\\]*)"$/;
const BASE64 = /^[A-Za-z0-9+/]+={0,2}$/;
// RFC 8941 headers are visible ASCII and spaces; anything else would make the Response constructor throw.
const HEADER_TEXT = /^[\x20-\x7E]+$/;

/**
 * True when `value` reads as the RFC 8941 dictionary expo-updates expects in `expo-signature`:
 * `sig="<base64>", keyid="main"[, alg="rsa-v1_5-sha256"]`, string members only.
 */
export function isSignatureHeader(value: string): boolean {
  if (value.length > 4096 || !HEADER_TEXT.test(value)) return false;
  const members = new Map<string, string>();
  for (const part of value.split(',')) {
    const match = SFV_MEMBER.exec(part.trim());
    if (!match) return false;
    const name = match[1] as string;
    const inner = match[2] as string;
    if (members.has(name)) return false;
    members.set(name, inner);
  }
  const sig = members.get('sig');
  if (sig === undefined || !BASE64.test(sig)) return false;
  if (members.get('keyid') !== 'main') return false;
  const alg = members.get('alg');
  return alg === undefined || alg === 'rsa-v1_5-sha256';
}

type Envelope = { signature: string; manifest: string };

/** The envelope's signature and manifest, or the reason it must not be served. */
function readEnvelope(raw: string, runtime: string): Envelope | { problem: string } {
  let envelope: unknown;
  try {
    envelope = JSON.parse(raw);
  } catch {
    return { problem: 'envelope-not-json' };
  }
  if (typeof envelope !== 'object' || envelope === null || Array.isArray(envelope)) {
    return { problem: 'envelope-not-object' };
  }
  const { format, runtimeVersion, signature, manifest } = envelope as Record<string, unknown>;
  if (format !== ENVELOPE_FORMAT) return { problem: 'envelope-format' };
  if (runtimeVersion !== runtime) return { problem: 'envelope-runtime' };
  if (typeof signature !== 'string' || !isSignatureHeader(signature)) return { problem: 'envelope-signature' };
  if (typeof manifest !== 'string' || manifest.length === 0) return { problem: 'envelope-manifest' };
  let parsed: unknown;
  try {
    parsed = JSON.parse(manifest);
  } catch {
    return { problem: 'manifest-not-json' };
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    return { problem: 'manifest-not-object' };
  }
  if ((parsed as Record<string, unknown>).runtimeVersion !== runtime) return { problem: 'manifest-runtime' };
  return { signature, manifest };
}

async function manifest(request: Request, env: Env): Promise<Response> {
  const headers = request.headers;
  if (headers.get('expo-platform') !== 'android') {
    log('bad-platform');
    return text(400, 'expo-platform must be android\n');
  }
  if (headers.get('expo-protocol-version') !== '1') {
    log('bad-protocol');
    return text(400, 'expo-protocol-version must be 1\n');
  }
  const runtime = headers.get('expo-runtime-version') ?? '';
  if (!RUNTIME_PATTERN.test(runtime)) {
    log('bad-runtime');
    return text(400, 'expo-runtime-version must be 40 lowercase hex characters\n');
  }

  let raw: string | null;
  try {
    const object = await env.UPDATES.get(updateKey(runtime));
    raw = object === null ? null : await object.text();
  } catch {
    console.error(JSON.stringify({ outcome: 'store-error', runtime }));
    return text(503, 'update store unavailable\n', { 'retry-after': '60' });
  }

  if (raw === null) {
    log('no-update', runtime);
    return new Response(null, { status: 204, headers: PROTOCOL_HEADERS });
  }

  const envelope = readEnvelope(raw, runtime);
  if ('problem' in envelope) {
    console.error(JSON.stringify({ outcome: envelope.problem, runtime }));
    return text(500, 'stored update is invalid\n');
  }

  log('update', runtime);
  return new Response(envelope.manifest, {
    status: 200,
    headers: {
      ...PROTOCOL_HEADERS,
      'content-type': 'application/json; charset=utf-8',
      'expo-signature': envelope.signature,
    },
  });
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const { pathname } = new URL(request.url);
    if (pathname !== MANIFEST_PATH && pathname !== '/healthz') return text(404, 'not found\n');
    // GET only: HEAD gets 405 too, so nothing but a full manifest answer ever carries expo-signature.
    if (request.method !== 'GET') return text(405, 'method not allowed\n', { allow: 'GET' });
    if (pathname === '/healthz') return text(200, 'ok');
    return manifest(request, env);
  },
} satisfies ExportedHandler<Env>;
