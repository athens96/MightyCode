// GitHub #101: the disk cleanup window's rules, apart from its drawing: what the host's rows mean, how sizes and ages read, and
// what applying would remove (the host's disk_cleanup/plan.rs `to_remove`, so the footer's total is what goes).

export type CleanupKind = 'child' | 'kept' | 'bot' | 'leftover' | 'cache';

/** One row the host offers (disk_cleanup/plan.rs `Candidate`). */
export interface CleanupRow {
  id: string;
  kind: CleanupKind;
  title: string;
  detail: string;
  path: string;
  bytes: number;
  lastUsed?: number | null;
  uncommitted: boolean;
  unmerged: boolean;
  busy: boolean;
  pinned: boolean;
  selected: boolean;
  parent?: string | null;
}

/** `diskCleanupScan`'s answer. */
export interface CleanupScan {
  available: boolean;
  free?: number | null;
  minimum: number;
  rows: CleanupRow[];
  refused: number;
}

/** `diskCleanupApply`'s answer. */
export interface CleanupApplied {
  removed: string[];
  failed: { id: string; title: string; reason: string }[];
  freed: number;
  free?: number | null;
  minimum: number;
  retry: number;
}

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

/** How long ago `ms` was, as a key and a count: just now, minutes, hours or days. */
export function age(ms: number | null | undefined, now: number): { key: string; count: number } | null {
  if (ms === null || ms === undefined || !Number.isFinite(ms)) return null;
  const minutes = Math.max(0, Math.floor((now - ms) / 60_000));
  if (minutes < 1) return { key: 'diskCleanup.age.now', count: 0 };
  if (minutes < 60) return { key: 'diskCleanup.age.minutes', count: minutes };
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return { key: 'diskCleanup.age.hours', count: hours };
  return { key: 'diskCleanup.age.days', count: Math.floor(hours / 24) };
}

/** Whether a row can be chosen: not pinned, and a cache no run uses now. */
export function choosable(row: CleanupRow): boolean {
  return !row.pinned && !row.busy;
}

/** The rows applying `chosen` removes: chosen worktrees, then chosen caches whose worktree does not go anyway. */
export function toRemove(rows: CleanupRow[], chosen: ReadonlySet<string>): CleanupRow[] {
  const whole = rows.filter((row) => row.kind !== 'cache' && chosen.has(row.id) && choosable(row));
  const going = new Set(whole.map((row) => row.id));
  const caches = rows.filter((row) => row.kind === 'cache' && chosen.has(row.id) && choosable(row) && !(row.parent && going.has(row.parent)));
  return [...whole, ...caches];
}

/** Whether a cache goes with its worktree because that worktree is chosen. */
export function goesWithParent(row: CleanupRow, chosen: ReadonlySet<string>): boolean {
  return row.kind === 'cache' && !!row.parent && chosen.has(row.parent);
}

/** Whether removing `rows` loses work: uncommitted files or commits no other branch holds. */
export function losesWork(rows: CleanupRow[]): boolean {
  return rows.some((row) => row.uncommitted || row.unmerged);
}

/** The rows chosen when the window opens (the host's defaults). */
export function initialChoice(rows: CleanupRow[]): Set<string> {
  return new Set(rows.filter((row) => row.selected && choosable(row)).map((row) => row.id));
}
