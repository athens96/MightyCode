import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import { mkdir, readFile, rename, writeFile } from 'node:fs/promises';
import { dirname } from 'node:path';

import { SERVER_ID_PATTERN } from './protocol.ts';

/** 32 random bytes, base64url without padding. */
export const HANDLE_PATTERN = /^[A-Za-z0-9_-]{43}$/;
/** FCM registration tokens: printable ASCII, no spaces. */
export const FCM_TOKEN_PATTERN = /^[\x21-\x7e]{20,4096}$/;

const DAY_MS = 86_400_000;

export function newPushSecret(): string {
  return randomBytes(32).toString('base64url');
}

function sha256Hex(value: string): string {
  return createHash('sha256').update(value, 'utf8').digest('hex');
}

export interface PushHandleRecord {
  readonly handle: string;
  /** SHA-256 of the phone's handle secret; the secret itself is never stored. */
  readonly secretHash: string;
  fcmToken: string;
  /** The host the handle was first used by; null until then. */
  serverId: string | null;
  readonly createdAt: number;
  usedAt: number;
}

export type BindResult =
  | { readonly kind: 'ok'; readonly fcmToken: string }
  | { readonly kind: 'unknown' }
  | { readonly kind: 'foreign' };

export interface PushStoreOptions {
  /** File on the server volume; '' keeps handles in memory only (tests, local runs). */
  readonly path: string;
  readonly maxHandles: number;
  /** Handles one FCM token may have (one per paired host); a further one replaces the token's least recently used. Default 16. */
  readonly maxPerToken?: number;
  /** Handles one serverId may have bound; a further first use replaces its least recently used. Default 32. */
  readonly maxPerServerId?: number;
  /** A handle neither refreshed nor used for this long is dropped. */
  readonly idleMs: number;
  readonly log: (line: string) => void;
}

function leastRecentlyUsed(records: readonly PushHandleRecord[]): PushHandleRecord | null {
  let oldest: PushHandleRecord | null = null;
  for (const record of records) if (oldest === null || record.usedAt < oldest.usedAt) oldest = record;
  return oldest;
}

function validRecord(value: unknown): value is PushHandleRecord {
  if (typeof value !== 'object' || value === null) return false;
  const r = value as Record<string, unknown>;
  return (
    typeof r['handle'] === 'string' && HANDLE_PATTERN.test(r['handle']) &&
    typeof r['secretHash'] === 'string' && /^[0-9a-f]{64}$/.test(r['secretHash']) &&
    typeof r['fcmToken'] === 'string' && FCM_TOKEN_PATTERN.test(r['fcmToken']) &&
    (r['serverId'] === null || (typeof r['serverId'] === 'string' && SERVER_ID_PATTERN.test(r['serverId']))) &&
    Number.isFinite(r['createdAt']) && Number.isFinite(r['usedAt'])
  );
}

/**
 * Push handles → FCM tokens. A handle is what a phone hands its hosts; the token
 * never leaves the relay. A handle answers only the first host that used it.
 *
 * What one party can fill is bounded: a token keeps at most `maxPerToken` handles and a
 * serverId at most `maxPerServerId` bound ones (the newest replaces the least recently
 * used), the same token bound twice to one serverId keeps only the newer handle (a phone
 * that registered again), and a full store evicts only idle or unbound handles (refusing
 * unauthenticated registrations rather than displacing bound pairings).
 */
export class PushHandleStore {
  readonly #records = new Map<string, PushHandleRecord>();
  /** The usedAt value last written to disk, per handle; keeps bind's daily write from being starved by its own updates. */
  readonly #persistedUsedAt = new Map<string, number>();
  readonly #options: PushStoreOptions;
  #writing: Promise<void> = Promise.resolve();

  private constructor(options: PushStoreOptions) {
    this.#options = options;
  }

  static async open(options: PushStoreOptions, now: number): Promise<PushHandleStore> {
    const store = new PushHandleStore(options);
    if (options.path !== '') await store.#load(now);
    return store;
  }

  get size(): number {
    return this.#records.size;
  }

  /** Whether some handle carries `fcmToken`. */
  hasToken(fcmToken: string): boolean {
    for (const record of this.#records.values()) if (record.fcmToken === fcmToken) return true;
    return false;
  }

  async register(fcmToken: string, now: number): Promise<{ handle: string; secret: string } | null> {
    if (!FCM_TOKEN_PATTERN.test(fcmToken)) return null;
    this.#dropIdle(now);
    const perToken = this.#options.maxPerToken ?? 16;
    for (;;) {
      const mine = [...this.#records.values()].filter((r) => r.fcmToken === fcmToken);
      if (mine.length < perToken) break;
      this.#records.delete(leastRecentlyUsed(mine)!.handle);
    }
    if (this.#records.size >= this.#options.maxHandles) {
      this.#options.log('[push] handle store full');
      // Only evict handles no host has bound yet (serverId === null); bound handles belong to
      // active pairings and cannot be displaced by unauthenticated registrations.
      const needed = this.#records.size - this.#options.maxHandles + 1;
      const unbound = [...this.#records.values()]
        .filter((r) => r.serverId === null)
        .sort((a, b) => a.usedAt - b.usedAt);
      if (unbound.length < needed) return null;
      for (const victim of unbound.slice(0, needed)) this.#records.delete(victim.handle);
    }
    const handle = newPushSecret();
    const secret = newPushSecret();
    this.#records.set(handle, { handle, secretHash: sha256Hex(secret), fcmToken, serverId: null, createdAt: now, usedAt: now });
    await this.#save();
    return { handle, secret };
  }

  async refresh(handle: string, secret: string, fcmToken: string, now: number): Promise<boolean> {
    const record = this.#owned(handle, secret);
    if (record === null || !FCM_TOKEN_PATTERN.test(fcmToken)) return false;
    record.fcmToken = fcmToken;
    record.usedAt = now;
    await this.#save();
    return true;
  }

  async remove(handle: string, secret: string): Promise<boolean> {
    if (this.#owned(handle, secret) === null) return false;
    this.#records.delete(handle);
    await this.#save();
    return true;
  }

  /** Read-only validation of whether `serverId` may use `handle`, without mutating bindings or quotas. */
  checkBind(handle: string, serverId: string): 'ok' | 'unknown' | 'foreign' {
    const record = this.#records.get(handle);
    if (record === undefined) return 'unknown';
    if (record.serverId !== null && record.serverId !== serverId) return 'foreign';
    return 'ok';
  }

  async bind(handle: string, serverId: string, now: number): Promise<BindResult> {
    const record = this.#records.get(handle);
    if (record === undefined) return { kind: 'unknown' };
    if (record.serverId !== null && record.serverId !== serverId) return { kind: 'foreign' };
    const firstUse = record.serverId === null;
    const stale = now - (this.#persistedUsedAt.get(handle) ?? record.usedAt) > DAY_MS;
    if (firstUse) this.#makeRoomFor(record, serverId);
    record.serverId = serverId;
    record.usedAt = now;
    // usedAt reaches the disk at most daily per handle (measured from the last write); it only feeds the idle sweep.
    if (firstUse || stale) await this.#save();
    return { kind: 'ok', fcmToken: record.fcmToken };
  }

  /** Drops a handle FCM called gone; false (and kept) when the phone has given it another token than `token` since. */
  async drop(handle: string, token: string): Promise<boolean> {
    const record = this.#records.get(handle);
    if (record === undefined) return true;
    if (record.fcmToken !== token) return false;
    this.#records.delete(handle);
    await this.#save();
    return true;
  }

  async flush(): Promise<void> {
    await this.#writing;
  }

  #owned(handle: string, secret: string): PushHandleRecord | null {
    const record = this.#records.get(handle);
    if (record === undefined || !HANDLE_PATTERN.test(secret)) return null;
    const stored = Buffer.from(record.secretHash, 'hex');
    const given = Buffer.from(sha256Hex(secret), 'hex');
    return stored.length === given.length && timingSafeEqual(stored, given) ? record : null;
  }

  /**
   * Before `record` is first bound to `serverId`: an older handle of the same token bound to
   * the same serverId goes (the phone registered again), and the serverId's least recently
   * used handles go until it is under its quota.
   */
  #makeRoomFor(record: PushHandleRecord, serverId: string): void {
    const quota = this.#options.maxPerServerId ?? 32;
    for (const other of [...this.#records.values()]) {
      if (other !== record && other.serverId === serverId && other.fcmToken === record.fcmToken) this.#records.delete(other.handle);
    }
    for (;;) {
      const bound = [...this.#records.values()].filter((r) => r !== record && r.serverId === serverId);
      if (bound.length < quota) return;
      this.#records.delete(leastRecentlyUsed(bound)!.handle);
    }
  }

  #dropIdle(now: number): void {
    for (const [handle, record] of this.#records) {
      if (now - record.usedAt > this.#options.idleMs) this.#records.delete(handle);
    }
  }

  async #load(now: number): Promise<void> {
    const path = this.#options.path;
    let text: string;
    try {
      text = await readFile(path, 'utf8');
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'ENOENT') return;
      throw error;
    }
    try {
      const parsed = JSON.parse(text) as { v?: unknown; handles?: unknown };
      if (parsed.v !== 1 || !Array.isArray(parsed.handles)) throw new Error('shape');
      for (const record of parsed.handles) {
        if (!validRecord(record)) continue;
        this.#records.set(record.handle, { ...record });
        this.#persistedUsedAt.set(record.handle, record.usedAt);
      }
    } catch {
      await rename(path, `${path}.unreadable-${now}`);
      this.#options.log('[push] handle store unreadable; moved aside, starting empty');
      return;
    }
    this.#dropIdle(now);
  }

  #save(): Promise<void> {
    const path = this.#options.path;
    if (path === '') return Promise.resolve();
    const snapshot = JSON.stringify({ v: 1, handles: [...this.#records.values()] });
    const written = new Map([...this.#records.values()].map((r) => [r.handle, r.usedAt] as const));
    this.#writing = this.#writing
      .then(async () => {
        await mkdir(dirname(path), { recursive: true, mode: 0o700 });
        const temporary = `${path}.tmp`;
        await writeFile(temporary, snapshot, { mode: 0o600 });
        await rename(temporary, path);
        this.#persistedUsedAt.clear();
        for (const [handle, usedAt] of written) this.#persistedUsedAt.set(handle, usedAt);
      })
      .catch((error: unknown) => {
        // Memory still answers; the next write tries again.
        this.#options.log(`[push] handle store write failed: ${(error as NodeJS.ErrnoException).code ?? 'error'}`);
      });
    return this.#writing;
  }
}
