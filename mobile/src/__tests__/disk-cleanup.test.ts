import type { DiskCleanupRow } from '@/api/types';
import { cleanupAge, formatBytes, initialChoice, losesWork, toRemove } from '@/lib/disk-cleanup';
import { notificationPath } from '@/lib/push/notification';

const row = (id: string, extra: Partial<DiskCleanupRow> = {}): DiskCleanupRow => ({
  id,
  kind: id.startsWith('cache:') ? 'cache' : 'kept',
  title: id,
  detail: '',
  path: `/root/${id}`,
  bytes: 1_000,
  lastUsed: null,
  uncommitted: false,
  unmerged: false,
  busy: false,
  pinned: false,
  selected: true,
  parent: null,
  ...extra,
});

describe('disk cleanup on the phone (GitHub #101)', () => {
  it('reads sizes and ages as the desktop window does', () => {
    expect(formatBytes(12_345_678_901)).toBe('12.3 GB');
    expect(formatBytes(0)).toBe('0 B');
    expect(cleanupAge(1_000 - 2 * 60 * 60_000, 1_000)).toEqual({ key: 'diskCleanup.age.hours', count: 2 });
  });

  it('never removes a pinned or busy row, and a worktree takes its caches', () => {
    const rows = [
      row('wt:a'),
      row('wt:b', { pinned: true }),
      row('wt:c', { unmerged: true, selected: false }),
      row('cache:a/target', { parent: 'wt:a' }),
      row('cache:d/target', { busy: true }),
    ];
    expect([...initialChoice(rows)]).toEqual(['wt:a', 'cache:a/target']);
    const all = new Set(rows.map((r) => r.id));
    expect(toRemove(rows, all).map((r) => r.id)).toEqual(['wt:a', 'wt:c']);
    expect(losesWork(toRemove(rows, all))).toBe(true);
  });

  it('opens the cleanup screen from its push', () => {
    expect(notificationPath({ storageId: 'h1', sessionId: 'disk-cleanup', kind: 'failed' })).toBe('/host/h1/disk-cleanup');
  });
});
