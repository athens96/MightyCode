import { requireOptionalNativeModule } from 'expo';
import type { MobileClient } from '@/api/client';
import { parseBots } from '@/lib/bots';
import { hasCapability, parseCapabilities } from '@/lib/capabilities';
import { parseLoops } from '@/lib/loops';
import { loadedHosts, withHostClient } from '@/lib/push/host-lease';
import { glanceSettings } from './settings';
import { parseGlanceUsage, summarize, type GlanceHost } from './model';
import { appReadings, readingSaver, widgetReadings, type WidgetReadings } from './push-widget';
import { updateWidget, widgetSnapshot, type WidgetSnapshot } from './widget';

/**
 * MC-475: the widget's ↻ button. The native provider starts this headless task (registered in index.js), even with the app
 * closed. It asks every paired computer once over the same leases a notification button uses, rebuilds the snapshot the app
 * would write and hands it to the widget. Like the app (MC-432), it keeps the last snapshot when no computer answers.
 */
export const WIDGET_REFRESH_TASK = 'MightyHomeWidgetRefresh';

/** Each computer's answer, the tunnel included; the native side gives the whole task 40 s. */
const HOST_TIMEOUT_MS = 20_000;

type Paired = Awaited<ReturnType<typeof loadedHosts>>;
type Reader = Pick<MobileClient, 'info' | 'state' | 'bots' | 'loops' | 'glance'>;

export interface RefreshDeps {
  paired(): Promise<Paired>;
  read<T>(hostId: string, use: (client: Reader, signal: AbortSignal) => Promise<T>): Promise<T>;
  showNames(): Promise<boolean>;
  write(snapshot: WidgetSnapshot | null): Promise<void>;
  end(): void;
  now(): number;
  /** Where the readings it took are kept, so the next push does not drop the computers it just read. */
  readings?: WidgetReadings;
}

/** One computer, read the way the tab poll reads it: state first, then the lists and usage its capabilities offer. */
export async function readHost(
  host: Paired['hosts'][number], paired: Pick<Paired, 'keys' | 'tokens' | 'status'>, deps: Pick<RefreshDeps, 'read' | 'now'>,
): Promise<GlanceHost> {
  const { id, name, pairedAt } = host;
  const base: GlanceHost = { id, name, pairedAt, checkedAt: 0 };
  if (!(paired.keys[id] || paired.tokens[id]) || paired.status[id]?.reachability === 'unauthorized') {
    return { ...base, name: '', revoked: true };
  }
  try {
    return await deps.read(id, async (client, signal) => {
      const caps = parseCapabilities(await client.info(signal));
      const state = await client.state({ wait: 0, signal });
      const optional = <T>(on: boolean, get: () => Promise<T>) => on ? get().catch(() => undefined) : Promise.resolve(undefined);
      const [bots, loops, usage] = await Promise.all([
        optional(hasCapability(caps, 'bots'), async () => parseBots(await client.bots(signal))),
        optional(hasCapability(caps, 'loops'), async () => parseLoops(await client.loops(signal))),
        optional(hasCapability(caps, 'glance'), async () => parseGlanceUsage(await client.glance(signal), deps.now())),
      ]);
      return {
        ...base, name: state.hostName || name, checkedAt: deps.now(), state, bots, loops, usage,
        unsupported: !hasCapability(caps, 'glance'),
        tasksReady: (!hasCapability(caps, 'bots') || !!bots) && (!hasCapability(caps, 'loops') || !!loops),
      };
    });
  } catch {
    return base;
  }
}

/** True when the widget got a new snapshot. The native "updating" mark always ends, written or not. */
export async function refreshWidget(deps: RefreshDeps): Promise<boolean> {
  try {
    const paired = await deps.paired();
    if (!paired.hosts.length) return false;
    const hosts = await Promise.all(paired.hosts.map((host) => readHost(host, paired, deps)));
    const summary = summarize(hosts, deps.now());
    if (!summary.connected) return false;
    const snapshot = widgetSnapshot(summary, paired.clientId ?? '', await deps.showNames(), deps.now());
    await deps.write(snapshot);
    // Kept as the open app keeps its own: a push right after redraws from these, not from older readings.
    const readings = deps.readings ?? widgetReadings;
    await readingSaver(readings)(appReadings(summary)).catch(() => undefined);
    if (snapshot) {
      await readings.saveRows({ at: deps.now(), active: snapshot.active, waiting: snapshot.needsAttention, tasks: snapshot.tasks })
        .catch(() => undefined);
    }
    return true;
  } catch {
    return false;
  } finally {
    deps.end();
  }
}

interface RefreshBridge {
  endHomeWidgetRefresh?(): void;
}

function nativeBridge(): RefreshBridge | null {
  try {
    return requireOptionalNativeModule<RefreshBridge>('MightyLiveProgress');
  } catch {
    return null;
  }
}

export const refreshDeps: RefreshDeps = {
  paired: loadedHosts,
  read: (hostId, use) => withHostClient(hostId, use, HOST_TIMEOUT_MS),
  showNames: async () => {
    await glanceSettings.ready;
    return glanceSettings.get();
  },
  write: updateWidget,
  end: () => {
    try {
      nativeBridge()?.endHomeWidgetRefresh?.();
    } catch {
      // The native mark ends by itself after its own time limit.
    }
  },
  now: Date.now,
};

/** The headless task's entry. */
export async function runWidgetRefresh(): Promise<void> {
  await refreshWidget(refreshDeps);
}
