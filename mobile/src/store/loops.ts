import { create } from 'zustand';
import type { MobileLoop, MobileLoops } from '@/api/types';
import { onHostRemoved } from '@/store/hosts';

/** MC-158: what the phone holds of one host's loops. */
export interface HostLoops {
  /** The last `GET /m1/loops`, and the `loopsRevision` of `/m1/state` it was read for. */
  data?: MobileLoops;
  revision?: number;
  /** Local actions since the last accepted list, independent of the desktop revision. */
  changes?: number;
  loading: boolean;
  error?: string;
  /** The host has no loop routes (an older desktop app): the screen asks for an update instead. */
  unsupported: boolean;
}

export type LoopsByHost = Record<string, HostLoops>;

const EMPTY: HostLoops = { loading: false, unsupported: false };

/** The loops read for `revision`: an answer for an older revision than the one held is dropped. */
export function applyLoops(
  state: LoopsByHost,
  hostId: string,
  data: MobileLoops,
  revision: number | undefined,
): LoopsByHost {
  const held = state[hostId] ?? EMPTY;
  if (revision !== undefined && held.revision !== undefined && revision < held.revision && held.data) {
    return held.loading ? { ...state, [hostId]: { ...held, loading: false } } : state;
  }
  const next: HostLoops = { data, loading: false, unsupported: false };
  if (revision !== undefined) next.revision = revision;
  return { ...state, [hostId]: next };
}

function changed(held: HostLoops = EMPTY): HostLoops {
  return { ...held, changes: (held.changes ?? 0) + 1 };
}

/** Replaces or inserts one updated loop immediately after pause/resume/stop/start. */
export function applyLoopRecord(state: LoopsByHost, hostId: string, updated: MobileLoop): LoopsByHost {
  const held = changed(state[hostId]);
  const data = held.data;
  if (!data) {
    return {
      ...state,
      [hostId]: {
        ...held,
        data: { protocol: 1, enabled: true, loops: [updated] },
        unsupported: false,
      },
    };
  }
  const exists = data.loops.some((l) => l.id === updated.id);
  const loops = exists ? data.loops.map((l) => (l.id === updated.id ? updated : l)) : [updated, ...data.loops];
  return { ...state, [hostId]: { ...held, data: { ...data, loops } } };
}

/** Removes one forgotten/discarded loop immediately from the local store. */
export function removeLoopRecord(state: LoopsByHost, hostId: string, loopId: string): LoopsByHost {
  // Even a loop missing from the cache can still be in a pending list.
  const held = changed(state[hostId]);
  const data = held.data;
  if (!data) return { ...state, [hostId]: held };
  const loops = data.loops.filter((l) => l.id !== loopId);
  return { ...state, [hostId]: { ...held, data: { ...data, loops } } };
}

/** A read under way, failed, or refused by a host without the routes; what was held stays on screen. */
export function markLoops(
  state: LoopsByHost,
  hostId: string,
  change: { loading?: boolean; error?: string | undefined; unsupported?: boolean },
): LoopsByHost {
  const held = state[hostId] ?? EMPTY;
  const next: HostLoops = { ...held };
  if (change.loading !== undefined) next.loading = change.loading;
  if ('error' in change) {
    if (change.error === undefined) delete next.error;
    else next.error = change.error;
  }
  if (change.unsupported !== undefined) next.unsupported = change.unsupported;
  if (next.loading === held.loading && next.error === held.error && next.unsupported === held.unsupported) return state;
  return { ...state, [hostId]: next };
}

/** A pairing removed: its loops go with it. */
export function forgetLoopsHost(state: LoopsByHost, hostId: string): LoopsByHost {
  if (!(hostId in state)) return state;
  const next = { ...state };
  delete next[hostId];
  return next;
}

interface LoopsStore {
  hosts: LoopsByHost;
  apply: (hostId: string, data: MobileLoops, revision: number | undefined) => void;
  applyRecord: (hostId: string, loop: MobileLoop) => void;
  removeRecord: (hostId: string, loopId: string) => void;
  mark: (hostId: string, change: { loading?: boolean; error?: string | undefined; unsupported?: boolean }) => void;
  clearHost: (hostId: string) => void;
}

export const useLoopsStore = create<LoopsStore>((set) => ({
  hosts: {},
  apply: (hostId, data, revision) => set((prev) => ({ hosts: applyLoops(prev.hosts, hostId, data, revision) })),
  applyRecord: (hostId, loop) => set((prev) => ({ hosts: applyLoopRecord(prev.hosts, hostId, loop) })),
  removeRecord: (hostId, loopId) => set((prev) => ({ hosts: removeLoopRecord(prev.hosts, hostId, loopId) })),
  mark: (hostId, change) => set((prev) => ({ hosts: markLoops(prev.hosts, hostId, change) })),
  clearHost: (hostId) => set((prev) => ({ hosts: forgetLoopsHost(prev.hosts, hostId) })),
}));

onHostRemoved((hostId) => useLoopsStore.getState().clearHost(hostId));

const refreshers = new Map<string, Set<() => void>>();

export function registerLoopsRefresh(hostId: string, refresh: () => void): () => void {
  const own = refreshers.get(hostId) ?? new Set();
  own.add(refresh);
  refreshers.set(hostId, own);
  return () => {
    own.delete(refresh);
    if (own.size === 0 && refreshers.get(hostId) === own) refreshers.delete(hostId);
  };
}

export function refreshLoops(hostId: string | undefined): void {
  if (!hostId) return;
  const first = refreshers.get(hostId)?.values().next().value;
  first?.();
}
