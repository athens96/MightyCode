import * as SecureStore from 'expo-secure-store';
import type { GlanceUsage } from '@/api/types';
import { setSecretItem, type SecretStore } from '@/lib/host-secrets';
import { combinedTokens, hostQuotas, hostTasks, parseGlanceUsage, type GlanceHost, type GlanceSummary } from './model';
import { updateWidget, WIDGET_TASKS, widgetSnapshot, type WidgetSnapshot } from './widget';

/**
 * MC-433: the phone's widget follows the computers with the app closed. Each sealed alert or live update carries the
 * computer's summary (what `GET /m1/glance` gives this phone, and how many tasks run or wait); the push handler keeps
 * it per computer, and with the app in the background rebuilds the widget from those readings, combining computers as
 * the app does. The app keeps the readings it gets while open too, so a push from one computer does not drop the
 * others it saw a moment ago.
 */
export interface WidgetReading {
  /** The pairing it belongs to: a reading never outlives a re-pairing. */
  pairedAt: string;
  /** Phone time it was received (or confirmed by the open app). */
  at: number;
  usage: GlanceUsage;
  tasks: number;
  waiting: number;
}

/** A reading counts as the computer being connected this long, as the app's glance does. */
export const READING_FRESH_MS = 15 * 60_000;
const PREFIX = 'mightycode.widget.reading.v1.';
/** The task rows the refresh button last drew, with the counts they belong to (0.8.7 review). */
const ROWS_KEY = 'mightycode.widget.rows.v1';

/** The widget's last task rows from a refresh; a push keeps them while its counts still match. */
export interface WidgetRows {
  at: number;
  active: number;
  waiting: number;
  tasks: WidgetSnapshot['tasks'];
}

function parseRows(text: string | null): WidgetRows | undefined {
  if (!text) return;
  try {
    const value = JSON.parse(text) as Partial<WidgetRows> | null;
    if (!value || typeof value.at !== 'number' || !Number.isFinite(value.at) || !Array.isArray(value.tasks)) return;
    const active = count(value.active, 1_000_000);
    const waiting = count(value.waiting, 1_000_000);
    if (active === undefined || waiting === undefined) return;
    const tasks = value.tasks.filter((task): task is WidgetSnapshot['tasks'][number] =>
      !!task && typeof task === 'object' && typeof task.key === 'string' &&
      (task.kind === 'session' || task.kind === 'bot' || task.kind === 'loop') &&
      (task.title === null || typeof task.title === 'string') && (task.host === null || typeof task.host === 'string') &&
      typeof task.waiting === 'boolean');
    return { at: value.at, active, waiting, tasks: tasks.slice(0, WIDGET_TASKS) };
  } catch {
    return;
  }
}

function count(value: unknown, max: number): number | undefined {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 && value <= max ? value : undefined;
}

/** A push's `widget`, validated as the glance it is plus its two counts; undefined for anything else. */
export function parsePushWidget(raw: unknown, now: number): Pick<WidgetReading, 'usage' | 'tasks' | 'waiting'> | undefined {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return;
  const usage = parseGlanceUsage(raw, now);
  const tasks = count((raw as Record<string, unknown>)['tasks'], 1_000_000);
  const waiting = count((raw as Record<string, unknown>)['waiting'], tasks ?? 0);
  if (!usage || tasks === undefined || waiting === undefined) return;
  return { usage, tasks, waiting };
}

function parseReading(text: string | null, now: number): WidgetReading | undefined {
  if (!text) return;
  try {
    const value = JSON.parse(text) as Partial<WidgetReading> | null;
    if (!value || typeof value.pairedAt !== 'string' || typeof value.at !== 'number' || !Number.isFinite(value.at)) return;
    const parsed = parsePushWidget({ ...value.usage, tasks: value.tasks, waiting: value.waiting }, now);
    return parsed && { pairedAt: value.pairedAt, at: value.at, ...parsed };
  } catch {
    return;
  }
}

/** The readings in the phone's keychain, one per computer (each a few hundred bytes). */
export function createWidgetReadings(store: SecretStore) {
  return {
    async load(ids: string[], now: number): Promise<Record<string, WidgetReading>> {
      const found: Record<string, WidgetReading> = {};
      await Promise.all(ids.map(async (id) => {
        const reading = parseReading(await store.getItemAsync(PREFIX + id).catch(() => null), now);
        if (reading) found[id] = reading;
      }));
      return found;
    },
    save(id: string, reading: WidgetReading): Promise<void> {
      return setSecretItem(store, PREFIX + id, JSON.stringify(reading));
    },
    forget(id: string): Promise<void> {
      return store.deleteItemAsync(PREFIX + id);
    },
    async loadRows(): Promise<WidgetRows | undefined> {
      return parseRows(await store.getItemAsync(ROWS_KEY).catch(() => null));
    },
    saveRows(rows: WidgetRows): Promise<void> {
      return setSecretItem(store, ROWS_KEY, JSON.stringify(rows));
    },
  };
}

export type WidgetReadings = ReturnType<typeof createWidgetReadings>;
export const widgetReadings = createWidgetReadings(SecureStore);

/**
 * The widget from the readings alone: the computers with a fresh reading of their current day count as connected and add
 * their cost, limits and task counts; the task list itself (names) only comes from the open app, so the widget asks to
 * open it when tasks run. Null when no computer has a fresh reading (the kept widget then stays, MC-432).
 */
export function widgetFromReadings(
  paired: { id: string; name: string; pairedAt: string }[],
  readings: Record<string, WidgetReading | undefined>,
  now: number,
): WidgetSnapshot | null {
  const hosts: GlanceHost[] = paired.map(({ id, name, pairedAt }) => {
    const reading = readings[id];
    const fresh = reading && reading.pairedAt === pairedAt && reading.at <= now + 60_000 &&
      now - reading.at < READING_FRESH_MS && reading.usage.todayUntil > now;
    return fresh ? { id, name, pairedAt, checkedAt: reading.at, usage: reading.usage } : { id, name, pairedAt, checkedAt: 0 };
  });
  const online = hosts.filter((host) => host.usage);
  if (!online.length) return null;
  const counted = online.map((host) => readings[host.id]!);
  const summary: GlanceSummary = {
    hosts,
    updatedAt: Math.max(...online.map((host) => host.checkedAt)),
    connected: online.length,
    tasks: [],
    needsAttention: 0,
    counts: combinedTokens(online, now),
    quotas: online.flatMap((host) => hostQuotas(host.usage).map((q) => ({ ...q, hostId: host.id }))),
  };
  const snapshot = widgetSnapshot(summary, '', false, now);
  if (!snapshot) return null;
  snapshot.active = counted.reduce((sum, r) => sum + r.tasks, 0);
  snapshot.needsAttention = counted.reduce((sum, r) => sum + r.waiting, 0);
  return snapshot;
}

/** The open app's readings, kept beside the pushed ones: each computer that answered with its usage, and its task counts. */
export function appReadings(summary: GlanceSummary): Record<string, WidgetReading> {
  const found: Record<string, WidgetReading> = {};
  for (const host of summary.hosts) {
    if (!host.state || !host.usage) continue;
    const tasks = hostTasks(host);
    found[host.id] = {
      pairedAt: host.pairedAt, at: host.checkedAt, usage: host.usage,
      tasks: tasks.length, waiting: tasks.filter((task) => task.waiting).length,
    };
  }
  return found;
}

const RESAVE_MS = 5 * 60_000;

/** Saves the app's readings; an unchanged one at most every five minutes (only to move its time on). */
export function readingSaver(readings: WidgetReadings) {
  const kept = new Map<string, { content: string; at: number }>();
  return (found: Record<string, WidgetReading>): Promise<void> => Promise.all(Object.entries(found).map(([id, reading]) => {
    const content = JSON.stringify({ ...reading, at: 0, usage: { ...reading.usage, measuredAt: 0 } });
    const last = kept.get(id);
    if (last && last.content === content && reading.at - last.at < RESAVE_MS) return Promise.resolve();
    kept.set(id, { content, at: reading.at });
    return readings.save(id, reading).catch(() => { kept.delete(id); });
  })).then(() => undefined);
}

export const saveAppReadings = readingSaver(widgetReadings);

/**
 * A push's summary from the computer paired as `storageId`: kept, and with the app in the background the widget rebuilt
 * from every computer's reading. In the foreground the app draws the widget itself.
 */
export async function followPushWidget(
  paired: { id: string; name: string; pairedAt: string }[],
  storageId: string,
  raw: unknown,
  now: number,
  background: boolean,
  readings: WidgetReadings = widgetReadings,
  write: (snapshot: WidgetSnapshot) => Promise<void> = updateWidget,
): Promise<void> {
  const host = paired.find((entry) => entry.id === storageId);
  const parsed = parsePushWidget(raw, now);
  if (!host || !parsed) return;
  // Alerts and live updates leave the computer from separate tasks and may arrive out of order: a summary the computer
  // measured before the one already kept is stale and changes nothing.
  const kept = (await readings.load([storageId], now))[storageId];
  if (kept && kept.pairedAt === host.pairedAt && parsed.usage.measuredAt < kept.usage.measuredAt) return;
  await readings.save(storageId, { pairedAt: host.pairedAt, at: now, ...parsed });
  if (!background) return;
  const snapshot = widgetFromReadings(paired, await readings.load(paired.map((entry) => entry.id), now), now);
  if (!snapshot) return;
  // A push names no tasks. The rows the refresh button drew a moment ago stay while the counts still match them.
  const rows = await readings.loadRows();
  if (rows && now - rows.at < READING_FRESH_MS && rows.at <= now + 60_000 &&
    rows.active === snapshot.active && rows.waiting === snapshot.needsAttention) {
    snapshot.tasks = rows.tasks;
  }
  await write(snapshot);
}
