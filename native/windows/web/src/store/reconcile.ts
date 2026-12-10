// MC-302: structural sharing for whole-model host pushes (shell, composer, cards, activity, loops).
// Preserving object references for unchanged slices lets React.memo and useStoreSelector skip re-renders.
import type { ShellModel } from '../shell/types';

function isPlainObject(value: unknown): value is Record<string, unknown> {
  if (typeof value !== 'object' || value === null) return false;
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

/** Writes an own data property without triggering prototype setters (e.g., an own `__proto__` key from JSON). */
function defineOwn(target: Record<string, unknown>, key: string, value: unknown): void {
  Object.defineProperty(target, key, { value, enumerable: true, writable: true, configurable: true });
}

/**
 * Reconciles `next` against `prev`, returning `prev` (or reusing unchanged sub-objects/arrays)
 * whenever values are deeply equal by `Object.is`.
 */
export function reconcileValue<T>(prev: T, next: T): T {
  if (Object.is(prev, next)) return prev;
  if (prev === null || next === null || typeof prev !== 'object' || typeof next !== 'object') {
    return next;
  }
  if (Array.isArray(prev) || Array.isArray(next)) {
    if (!Array.isArray(prev) || !Array.isArray(next)) return next;
    let same = prev.length === next.length;
    const out = new Array<unknown>(next.length);
    for (let i = 0; i < next.length; i += 1) {
      const item = i < prev.length ? reconcileValue(prev[i], next[i]) : next[i];
      out[i] = item;
      if (same && !Object.is(item, prev[i])) same = false;
    }
    return (same ? prev : out) as T;
  }
  if (!isPlainObject(prev) || !isPlainObject(next)) return next;

  const nextKeys = Object.keys(next);
  const prevKeys = Object.keys(prev);
  let same = prevKeys.length === nextKeys.length;
  const out: Record<string, unknown> = {};
  for (const key of nextKeys) {
    const hasPrev = Object.prototype.hasOwnProperty.call(prev, key);
    const value = hasPrev ? reconcileValue(prev[key], next[key]) : next[key];
    defineOwn(out, key, value);
    if (same && (!hasPrev || !Object.is(value, prev[key]))) same = false;
  }
  return (same ? prev : out) as T;
}

/**
 * Reconciles a list of `{ id: string }` records by id so reordering or adding/removing one record
 * keeps object identity for every unchanged record.
 */
export function reconcileById<T extends { id: string }>(
  prev: readonly T[] | undefined,
  next: readonly T[],
): readonly T[] {
  if (prev === next) return prev;
  if (!prev || prev.length === 0) return next.length === 0 && prev ? prev : next;
  const byId = new Map<string, T>();
  for (const item of prev) byId.set(item.id, item);
  let same = prev.length === next.length;
  const out = new Array<T>(next.length);
  for (let i = 0; i < next.length; i += 1) {
    const candidate = next[i]!;
    const prior = byId.get(candidate.id);
    const merged = prior !== undefined ? reconcileValue(prior, candidate) : candidate;
    out[i] = merged;
    if (same && !Object.is(merged, prev[i])) same = false;
  }
  return same ? prev : out;
}

/** Reconciles a freshly deserialized host `ShellModel` against the previous one. */
export function reconcileShell(prev: ShellModel | null, next: ShellModel): ShellModel {
  if (prev === null || prev === next) return next;
  const panes = reconcileById(prev.panes, next.panes) as ShellModel['panes'];
  const workspaces = reconcileById(prev.workspaces, next.workspaces) as ShellModel['workspaces'];
  const bots = next.bots ? (reconcileById(prev.bots, next.bots) as ShellModel['bots']) : undefined;
  const servers = next.servers ? (reconcileById(prev.servers, next.servers) as ShellModel['servers']) : undefined;

  const nextKeys = Object.keys(next) as (keyof ShellModel)[];
  const prevKeys = Object.keys(prev) as (keyof ShellModel)[];
  let same = prevKeys.length === nextKeys.length;
  const out: Record<string, unknown> = {};

  for (const key of nextKeys) {
    let value: unknown;
    if (key === 'panes') value = panes;
    else if (key === 'workspaces') value = workspaces;
    else if (key === 'bots') value = bots;
    else if (key === 'servers') value = servers;
    else {
      const hasPrev = Object.prototype.hasOwnProperty.call(prev, key);
      value = hasPrev ? reconcileValue(prev[key], next[key]) : next[key];
    }
    defineOwn(out, key, value);
    if (same && (!Object.prototype.hasOwnProperty.call(prev, key) || !Object.is(value, prev[key]))) {
      same = false;
    }
  }
  return same ? prev : (out as unknown as ShellModel);
}
