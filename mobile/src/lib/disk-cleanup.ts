// GitHub #101: the phone's disk cleanup rules, as the desktop window's (native/windows/web/src/dialogs/diskCleanupRules.ts): how
// sizes and ages read, which rows may be chosen and what applying removes (the host's disk_cleanup/plan.rs `to_remove`).
import type { DiskCleanupRow } from '@/api/types';

/** `12.3 GB`, `512 MB`, `0 B` in decimal units, as the volume's free space is said. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const digits = unit >= 3 && value < 100 ? 1 : 0;
  return `${value.toFixed(digits)} ${units[unit]}`;
}

/** How long ago `ms` was, as a locale key and a count. */
export function cleanupAge(ms: number | null | undefined, now: number): { key: string; count: number } | null {
  if (ms === null || ms === undefined || !Number.isFinite(ms)) return null;
  const minutes = Math.max(0, Math.floor((now - ms) / 60_000));
  if (minutes < 1) return { key: 'diskCleanup.age.now', count: 0 };
  if (minutes < 60) return { key: 'diskCleanup.age.minutes', count: minutes };
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return { key: 'diskCleanup.age.hours', count: hours };
  return { key: 'diskCleanup.age.days', count: Math.floor(hours / 24) };
}

/** Whether a row can be chosen: not pinned, and a cache no run uses now. */
export function choosable(row: DiskCleanupRow): boolean {
  return !row.pinned && !row.busy;
}

/** The rows applying `chosen` removes: chosen worktrees, then chosen caches whose worktree does not go anyway. */
export function toRemove(rows: readonly DiskCleanupRow[], chosen: ReadonlySet<string>): DiskCleanupRow[] {
  const whole = rows.filter((row) => row.kind !== 'cache' && chosen.has(row.id) && choosable(row));
  const going = new Set(whole.map((row) => row.id));
  const caches = rows.filter(
    (row) => row.kind === 'cache' && chosen.has(row.id) && choosable(row) && !(row.parent && going.has(row.parent)),
  );
  return [...whole, ...caches];
}

/** The rows chosen when the screen opens (the host's defaults). */
export function initialChoice(rows: readonly DiskCleanupRow[]): Set<string> {
  return new Set(rows.filter((row) => row.selected && choosable(row)).map((row) => row.id));
}

/** Whether removing `rows` loses work: uncommitted files or commits no other branch holds. */
export function losesWork(rows: readonly DiskCleanupRow[]): boolean {
  return rows.some((row) => row.uncommitted || row.unmerged);
}
