import { create } from 'zustand';
import type { MobileClient } from '@/api/client';
import type { GlanceUsage, MobileState } from '@/api/types';
import { hasCapability } from '@/lib/capabilities';
import { parseGlanceUsage, type GlanceHost } from '@/lib/glance/model';
import { widgetReadings } from '@/lib/glance/push-widget';
import { useBotsStore } from '@/store/bots';
import { onHostRemoved, useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useLoopsStore } from '@/store/loops';

/** User-facing data is derived from the tab poll, never from transcripts, pushes or cached session details. */
interface Reading {
  pairedAt: string;
  checkedAt: number;
  scope?: string;
  requestedAt?: number;
  usage?: GlanceUsage;
}

type Readings = Record<string, Reading | undefined>;
export const useGlanceStore = create<{ readings: Readings }>(() => ({ readings: {} }));
const requests = new Map<string, AbortController>();
const USAGE_INTERVAL = 30_000;

function record(id: string, reading: Reading | undefined): void {
  useGlanceStore.setState(({ readings }) => {
    const next = { ...readings };
    if (reading) next[id] = reading;
    else delete next[id];
    return { readings: next };
  });
}

export function disconnectGlance(id: string, forget = false): void {
  requests.get(id)?.abort();
  requests.delete(id);
  const reading = useGlanceStore.getState().readings[id];
  if (!reading) return;
  if (forget) record(id, undefined);
  else if (reading.scope !== undefined) record(id, { pairedAt: reading.pairedAt, checkedAt: reading.checkedAt });
}

onHostRemoved((id) => {
  disconnectGlance(id, true);
  // MC-433: the computer's kept widget reading goes with its pairing.
  void widgetReadings.forget(id).catch(() => undefined);
});

export function glanceScope(data: MobileState): string {
  return JSON.stringify([data.glanceRevision, data.workspaces.map((w) => w.id).sort()]);
}

export function stillPaired(id: string, pairedAt: string): boolean {
  const { hosts, keys, tokens, status } = useHostsStore.getState();
  return !!(keys[id] || tokens[id]) && status[id]?.reachability !== 'unauthorized' &&
    hosts.some((host) => host.id === id && host.pairedAt === pairedAt);
}

/**
 * Only /m1/state establishes reachability. A successful wait with no revision change is a real observation too.
 * Glance runs beside it and cannot hold it up. A new permission scope invalidates previous and in-flight answers.
 */
export function observeGlance(
  id: string, pairedAt: string, client: Pick<MobileClient, 'glance'>, data: MobileState, fresh: boolean,
): void {
  if (!stillPaired(id, pairedAt)) return;
  const state = useLiveStore.getState().states[id];
  if (!state || state.revision !== data.revision || glanceScope(state) !== glanceScope(data)) return;
  syncUsage(id, client, { pairedAt, scope: glanceScope(state), checkedAt: Date.now() }, fresh);
}

/** /m1/info sometimes arrives after /m1/state. Start the first read promptly without advancing the sync time. */
export function syncGlanceCapability(id: string, pairedAt: string, client: Pick<MobileClient, 'glance'>): void {
  const reading = useGlanceStore.getState().readings[id];
  const state = useLiveStore.getState().states[id];
  if (!state || !reading || reading.pairedAt !== pairedAt || !stillPaired(id, pairedAt) ||
      reading.scope !== glanceScope(state) || Date.now() - reading.checkedAt > USAGE_INTERVAL) return;
  syncUsage(id, client, { pairedAt, scope: reading.scope, checkedAt: reading.checkedAt }, false);
}

function syncUsage(id: string, client: Pick<MobileClient, 'glance'>, next: Reading, fresh: boolean): void {
  const { scope, pairedAt, checkedAt } = next;
  const previous = useGlanceStore.getState().readings[id];
  const now = Date.now();
  const supported = hasCapability(useLiveStore.getState().capabilities[id], 'glance');
  const same = previous?.pairedAt === pairedAt && previous.scope === scope && supported;
  const recent = same && previous.requestedAt && previous.requestedAt <= now && now - previous.requestedAt < USAGE_INTERVAL &&
    (!previous.usage || previous.usage.todayUntil > now);
  if (!fresh && recent) {
    if (previous.checkedAt !== checkedAt) record(id, { ...previous, checkedAt });
    return;
  }
  requests.get(id)?.abort();
  requests.delete(id);
  if (!supported) {
    record(id, next);
    return;
  }

  next.requestedAt = now;
  // The cadence limits network reads, not the lifetime of a confirmed measurement. Keep it while the
  // same authorized day refreshes. Errors replace it with unknown, and scope changes never inherit it.
  if (same && previous.usage && previous.usage.todayUntil > now) next.usage = previous.usage;
  const controller = new AbortController();
  requests.set(id, controller);
  record(id, next);
  void client.glance(controller.signal).then(parseGlanceUsage).catch(() => undefined).then((usage) => {
    if (controller.signal.aborted || requests.get(id) !== controller) return;
    requests.delete(id);
    const held = useGlanceStore.getState().readings[id];
    const current = useLiveStore.getState();
    const state = current.states[id];
    if (!state || glanceScope(state) !== scope || !held || held.scope !== scope || !stillPaired(id, pairedAt) ||
        !hasCapability(current.capabilities[id], 'glance')) return;
    record(id, { ...held, usage });
  });
}

type Hosts = ReturnType<typeof useHostsStore.getState>;
type Live = ReturnType<typeof useLiveStore.getState>;
type Bots = ReturnType<typeof useBotsStore.getState>['hosts'];
type Loops = ReturnType<typeof useLoopsStore.getState>['hosts'];

/** Read matched revisions only. Losing access to a workspace may also remove its bots and loops. */
export function glanceHosts(
  paired: Pick<Hosts, 'hosts' | 'tokens' | 'keys' | 'status'>,
  live: Pick<Live, 'states' | 'capabilities'>, bots: Bots, loops: Loops, readings: Readings, now: number,
): GlanceHost[] {
  return paired.hosts.map(({ id, name, pairedAt }) => {
    const state = live.states[id];
    const reading = readings[id];
    const same = reading && reading.pairedAt === pairedAt;
    const access = (paired.tokens[id] || paired.keys[id]) && paired.status[id]?.reachability !== 'unauthorized';
    const host: GlanceHost = { id, name: access ? name : '', pairedAt, checkedAt: same && access ? reading.checkedAt : 0 };
    if (!access) return { ...host, revoked: true };
    const reach = paired.status[id]?.reachability;
    if (!same || reach === 'offline' || reach === 'relay-offline' || !state ||
        now - reading.checkedAt > 15 * 60_000 || reading.scope !== glanceScope(state)) {
      return host;
    }
    host.state = state;
    host.name = state.hostName || name;
    const caps = live.capabilities[id];
    const b = bots[id];
    const l = loops[id];
    if (hasCapability(caps, 'bots') && b && !b.rechecking && !b.error && !b.unsupported && b.revision === state.botsRevision) {
      host.bots = b.data;
    }
    if (hasCapability(caps, 'loops') && l && !l.error && !l.unsupported && l.revision === state.loopsRevision) {
      host.loops = l.data;
    }
    host.tasksReady = !!caps && (!hasCapability(caps, 'bots') || !!host.bots || !!b?.unsupported) &&
      (!hasCapability(caps, 'loops') || !!host.loops || !!l?.unsupported);
    if (hasCapability(caps, 'glance')) host.usage = reading.usage;
    else if (caps) host.unsupported = true;
    return host;
  });
}
