/**
 * MC-220: the global send window counts a send from when it ended, so a slow send (a busy runner, a slow FCM) does not find the
 * window already spent by the time it answers; a send still under way counts too, so sends side by side never pass the limit.
 * The limiter runs on a small stand-in of the object's SQL storage (the four statements it uses).
 */

import { describe, expect, it, vi } from 'vitest';

vi.mock('cloudflare:workers', () => ({
  DurableObject: class DurableObject {},
}));

import { SqlWindowLimiter } from '../src/push.ts';

interface Row {
  id: number;
  bucket: string;
  key: string;
  at: number;
}

function storage(): { sql: SqlStorage; rows: Row[] } {
  const rows: Row[] = [];
  let last = 0;
  const cursor = (value: Record<string, unknown>) => ({ one: () => value, toArray: () => [value] });
  const exec = (query: string, ...args: unknown[]) => {
    const q = query.replace(/\s+/g, ' ').trim();
    if (q.startsWith('INSERT INTO rate_events')) {
      const [bucket, key, at] = args as [string, string, number];
      rows.push({ id: ++last, bucket, key, at });
      return cursor({});
    }
    if (q.startsWith('SELECT last_insert_rowid()')) return cursor({ id: last });
    if (q.startsWith('SELECT COUNT(*)')) {
      const [bucket, key, after] = args as [string, string, number];
      const found = rows.filter((r) => r.bucket === bucket && r.key === key && r.at > after);
      return cursor({ n: found.length, oldest: found.length ? Math.min(...found.map((r) => r.at)) : null });
    }
    if (q.startsWith('UPDATE rate_events SET at')) {
      const [at, id, bucket] = args as [number, number, string];
      for (const r of rows) if (r.id === id && r.bucket === bucket && r.at < at) r.at = at;
      return cursor({});
    }
    if (q.startsWith('DELETE FROM rate_events')) {
      const [bucket, before] = args as [string, number];
      for (let i = rows.length - 1; i >= 0; i--) if (rows[i]!.bucket === bucket && rows[i]!.at <= before) rows.splice(i, 1);
      return cursor({});
    }
    throw new Error(`unexpected statement: ${q}`);
  };
  return { sql: { exec } as unknown as SqlStorage, rows };
}

describe('MC-220: the global send window', () => {
  it('counts a slow send from when it ended', () => {
    const { sql } = storage();
    const limiter = new SqlWindowLimiter(sql, 'send-global', 600, 1);
    expect(limiter.check('*', 0).ok).toBe(true);
    const slot = limiter.record('*', 0);
    // The send took 900 ms, longer than the window: it still holds the window from its end.
    limiter.restamp(slot, 900);
    const next = limiter.check('*', 950);
    expect(next.ok).toBe(false);
    if (!next.ok) expect(next.retryAfterSecs).toBe(1);
    expect(limiter.check('*', 1501).ok).toBe(true);
  });

  it('counts a send still under way, so sends side by side never pass the limit', () => {
    const { sql } = storage();
    const limiter = new SqlWindowLimiter(sql, 'send-global', 600, 1);
    limiter.record('*', 0);
    expect(limiter.check('*', 10).ok).toBe(false);
  });

  it('never moves an event earlier, nor one of another bucket', () => {
    const { sql, rows } = storage();
    const global = new SqlWindowLimiter(sql, 'send-global', 600, 5);
    const other = new SqlWindowLimiter(sql, 'send-ip', 600, 5);
    const slot = global.record('*', 500);
    global.restamp(slot, 100);
    expect(rows.find((r) => r.id === slot)?.at).toBe(500);
    other.restamp(slot, 900);
    expect(rows.find((r) => r.id === slot)?.at).toBe(500);
    // The sweep drops what the window no longer holds.
    global.sweep(1200);
    expect(rows).toHaveLength(0);
  });
});
