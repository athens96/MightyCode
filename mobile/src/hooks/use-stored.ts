import { useEffect, useMemo } from 'react';
import type { MobileClient } from '@/api/client';
import type { Capability, MobileBots, MobileLoops, MobileSessionDetail, MobileState } from '@/api/types';
import { useBotsStore, type HostBots } from '@/store/bots';
import { useHostsStore } from '@/store/hosts';
import { useDetailReceivedAt, useHostClient, useHostState, useLiveStore, useSessionDetail } from '@/store/live';
import { useLoopsStore, type HostLoops } from '@/store/loops';
import { storedDetailKey, useStoredStore, type Stored } from '@/store/stored';
import { loadStoredDetail } from '@/store/stored-data';

/**
 * MC-545: what a screen shows — the computer's own answer, or what the phone kept while it has not answered yet. `storedAt` is
 * set only for the latter (when it was received): the screen says so, stops its clocks there and offers no action on it.
 */

export function useShownState(hostId: string | undefined): { state: MobileState | undefined; storedAt: number | undefined } {
  const live = useHostState(hostId);
  const stored = useStoredStore((store) => (hostId ? store.state[hostId] : undefined));
  return live || !stored ? { state: live, storedAt: undefined } : { state: stored.data, storedAt: stored.receivedAt };
}

/** Every computer's pane list, by host id, for a screen that shows them together. */
export function useShownStates(): Record<string, MobileState> {
  const live = useLiveStore((store) => store.states);
  const stored = useStoredStore((store) => store.state);
  return useMemo(() => {
    const kept = Object.entries(stored).map(([hostId, record]) => [hostId, record.data] as const);
    return kept.length === 0 ? live : { ...Object.fromEntries(kept), ...live };
  }, [live, stored]);
}

/** When the oldest of the shown lists that no computer has answered for yet was received; undefined when all are live. */
export function useOldestStoredAt(): number | undefined {
  const live = useLiveStore((store) => store.states);
  const stored = useStoredStore((store) => store.state);
  return useMemo(() => {
    const times = Object.entries(stored).flatMap(([hostId, record]) => (live[hostId] ? [] : [record.receivedAt]));
    return times.length > 0 ? Math.min(...times) : undefined;
  }, [live, stored]);
}

/**
 * The host's capabilities for what a screen shows. Requests are decided by the live list alone (`useCapabilities`): the computer
 * may have changed since, and an older one refuses names it does not know.
 */
export function useShownCapabilities(hostId: string | undefined, live: Capability[]): Capability[] {
  const stored = useStoredStore((store) => (hostId ? store.info[hostId]?.data.capabilities : undefined));
  return live.length > 0 || !stored ? live : stored;
}

/** One conversation, read from its file when it is opened before the computer sent it. */
export function useShownDetail(
  hostId: string | undefined,
  sessionId: string | undefined,
): { detail: MobileSessionDetail | undefined; receivedAt: number | undefined; storedAt: number | undefined } {
  const live = useSessionDetail(hostId, sessionId);
  const receivedAt = useDetailReceivedAt(hostId, sessionId);
  const stored = useStoredStore((store) =>
    hostId && sessionId ? store.details[storedDetailKey(hostId, sessionId)] : undefined,
  );
  const loaded = useHostsStore((store) => store.loaded);
  const held = live !== undefined;
  useEffect(() => {
    if (loaded && hostId && sessionId && !held) void loadStoredDetail(hostId, sessionId);
  }, [held, hostId, loaded, sessionId]);
  if (live || !stored) return { detail: live, receivedAt, storedAt: undefined };
  return { detail: stored.data, receivedAt: stored.receivedAt, storedAt: stored.receivedAt };
}

/**
 * The client for an action on one of the host's bots: none while the bots are only the stored ones, so every button that needs
 * one is off until the computer has said how they stand now.
 */
export function useBotsClient(hostId: string): MobileClient | undefined {
  const client = useHostClient(hostId);
  const entry = useShownBots(hostId);
  return !entry?.rechecking && entry?.storedAt === undefined ? client : undefined;
}

export type ShownBots = HostBots & { storedAt?: number };
export type ShownLoops = HostLoops & { storedAt?: number };

type Entry<T> = { data?: T; loading: boolean; error?: string; unsupported: boolean };

/** `live` with the stored data in the place of the data it does not have yet; its loading and error stay its own. */
function shown<T, E extends Entry<T>>(live: E | undefined, stored: Stored<T> | undefined): (E & { storedAt?: number }) | undefined {
  if (!stored || live?.data || live?.unsupported) return live;
  const base = live ?? ({ loading: false, unsupported: false } as E);
  return { ...base, data: stored.data, storedAt: stored.receivedAt };
}

function shownAll<T, E extends Entry<T>>(
  live: Record<string, E>,
  stored: Record<string, Stored<T>>,
): Record<string, E & { storedAt?: number }> {
  const out: Record<string, E & { storedAt?: number }> = { ...live };
  for (const [hostId, record] of Object.entries(stored)) out[hostId] = shown<T, E>(live[hostId], record)!;
  return out;
}

export function useShownBots(hostId: string | undefined): ShownBots | undefined {
  const live = useBotsStore((store) => (hostId ? store.hosts[hostId] : undefined));
  const stored = useStoredStore((store) => (hostId ? store.bots[hostId] : undefined));
  return useMemo(() => shown<MobileBots, HostBots>(live, stored), [live, stored]);
}

export function useShownLoops(hostId: string | undefined): ShownLoops | undefined {
  const live = useLoopsStore((store) => (hostId ? store.hosts[hostId] : undefined));
  const stored = useStoredStore((store) => (hostId ? store.loops[hostId] : undefined));
  return useMemo(() => shown<MobileLoops, HostLoops>(live, stored), [live, stored]);
}

export function useShownBotsByHost(): Record<string, ShownBots> {
  const live = useBotsStore((store) => store.hosts);
  const stored = useStoredStore((store) => store.bots);
  return useMemo(() => shownAll<MobileBots, HostBots>(live, stored), [live, stored]);
}

export function useShownLoopsByHost(): Record<string, ShownLoops> {
  const live = useLoopsStore((store) => store.hosts);
  const stored = useStoredStore((store) => store.loops);
  return useMemo(() => shownAll<MobileLoops, HostLoops>(live, stored), [live, stored]);
}
