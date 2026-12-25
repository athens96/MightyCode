import { create } from 'zustand';
import type { Capability, MobileBots, MobileLoops, MobileSessionDetail, MobileState } from '@/api/types';
import { KEY_SEPARATOR } from '@/lib/keys';
import type { HostIdentity } from '@/lib/provider-host';

/**
 * MC-545: what the phone kept of its computers from an earlier run, read back from its files (`stored-data.ts`). Held apart from
 * the live stores on purpose: a merge, a delta base, a notification, a widget or a badge only ever reads those, so nothing stored
 * can stand in for an answer there. A screen shows a stored record while the live store holds none (`hooks/use-stored.ts`), and the
 * first live answer drops it.
 */
export interface Stored<T> {
  data: T;
  /** When the computer sent it (phone clock, ms). */
  receivedAt: number;
}

/** What `/m1/info` said. */
export interface StoredInfo {
  capabilities: Capability[];
  identity?: HostIdentity;
}

export interface StoredLists {
  info: StoredInfo;
  state: MobileState;
  bots: MobileBots;
  loops: MobileLoops;
}

export type StoredListKind = keyof StoredLists;

type ByHost = { [Kind in StoredListKind]: Record<string, Stored<StoredLists[Kind]>> };

interface StoredStore extends ByHost {
  /** By host and session (`storedDetailKey`). */
  details: Record<string, Stored<MobileSessionDetail>>;
  putList: <Kind extends StoredListKind>(kind: Kind, hostId: string, record: Stored<StoredLists[Kind]>) => void;
  dropList: (kind: StoredListKind, hostId: string) => void;
  putDetail: (hostId: string, sessionId: string, record: Stored<MobileSessionDetail>) => void;
  dropDetail: (hostId: string, sessionId: string) => void;
  clearHost: (hostId: string) => void;
}

export function storedDetailKey(hostId: string, sessionId: string): string {
  return `${hostId}${KEY_SEPARATOR}${sessionId}`;
}

function without<T>(records: Record<string, T>, key: string): Record<string, T> {
  if (!(key in records)) return records;
  const next = { ...records };
  delete next[key];
  return next;
}

export const useStoredStore = create<StoredStore>((set) => ({
  info: {},
  state: {},
  bots: {},
  loops: {},
  details: {},

  putList: (kind, hostId, record) => set((prev) => ({ [kind]: { ...prev[kind], [hostId]: record } })),
  dropList: (kind, hostId) =>
    set((prev) => (hostId in prev[kind] ? { [kind]: without<unknown>(prev[kind], hostId) } : prev)),
  putDetail: (hostId, sessionId, record) =>
    set((prev) => ({ details: { ...prev.details, [storedDetailKey(hostId, sessionId)]: record } })),
  dropDetail: (hostId, sessionId) =>
    set((prev) => {
      const details = without(prev.details, storedDetailKey(hostId, sessionId));
      return details === prev.details ? prev : { details };
    }),
  clearHost: (hostId) =>
    set((prev) => ({
      info: without(prev.info, hostId),
      state: without(prev.state, hostId),
      bots: without(prev.bots, hostId),
      loops: without(prev.loops, hostId),
      details: Object.fromEntries(
        Object.entries(prev.details).filter(([key]) => !key.startsWith(`${hostId}${KEY_SEPARATOR}`)),
      ),
    })),
}));
