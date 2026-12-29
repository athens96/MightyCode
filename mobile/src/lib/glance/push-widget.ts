import * as SecureStore from 'expo-secure-store';
import type { GlanceUsage } from '@/api/types';
import { setSecretItem, type SecretStore } from '@/lib/host-secrets';
import { combinedTokens, hostQuotas, parseGlanceUsage, planSteps, type GlanceHost, type GlanceSummary } from './model';
import { updateWidget, WIDGET_TASKS, widgetSnapshot, widgetTask, type WidgetSnapshot } from './widget';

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
  /** MC-567: the widget rows of those tasks, waiting ones first; undefined when only the counts are known. */
  rows?: WidgetRow[];
  /** Phone time the rows were read. A push without rows keeps them only while they are fresh and the counts still match. */
  rowsAt?: number;
}

/** What draws a computer's rows: this install's id for their links, and whether names may be shown. */
export interface RowNames {
  salt: string;
  showNames: boolean;
}

/** A reading counts as the computer being connected this long, as the app's glance does. */
export const READING_FRESH_MS = 15 * 60_000;
const PREFIX = 'mightycode.widget.reading.v1.';
/** Until 0.8.14: one list of the refresh button's rows. The rows live in each computer's reading now (MC-567). */
const OLD_ROWS_KEY = 'mightycode.widget.rows.v1';
/** The most rows a push names and a reading keeps; the widget draws the first {@link WIDGET_TASKS} of all computers. */
export const READING_ROWS = 8;

type WidgetRow = WidgetSnapshot['tasks'][number];

/** A task as a push names it: what it is, its id and whether it waits. Never its title (MC-567). */
export interface PushRow {
  kind: WidgetRow['kind'];
  id: string;
  waiting: boolean;
  /** MC-570: where its plan stands, when it has one. */
  step?: number;
  total?: number;
}

const KINDS: Record<string, PushRow['kind']> = { s: 'session', b: 'bot', l: 'loop' };

/** A push's `rows`, or undefined when it has none, one is malformed, or they contradict its counts. */
function parsePushRows(raw: unknown, tasks: number, waiting: number): PushRow[] | undefined {
  if (!Array.isArray(raw) || raw.length > READING_ROWS || raw.length > tasks) return;
  const rows: PushRow[] = [];
  for (const entry of raw) {
    if (!Array.isArray(entry)) return;
    const [kind, id, waits, step, total] = entry as unknown[];
    if (typeof kind !== 'string' || !Object.hasOwn(KINDS, kind) || typeof id !== 'string' || !id || id.length > 128 ||
      (waits !== 0 && waits !== 1)) return;
    rows.push({ kind: KINDS[kind]!, id, waiting: waits === 1, ...planSteps(step, total) });
  }
  return rows.filter((row) => row.waiting).length <= waiting ? rows : undefined;
}

function isRow(row: unknown): row is WidgetRow {
  if (!row || typeof row !== 'object') return false;
  const { key, kind, title, host, waiting, step, total } = row as Partial<WidgetRow>;
  return typeof key === 'string' && (kind === 'session' || kind === 'bot' || kind === 'loop') &&
    (title === null || typeof title === 'string') && (host === null || typeof host === 'string') && typeof waiting === 'boolean' &&
    ((step === undefined && total === undefined) || !!planSteps(step, total));
}

function count(value: unknown, max: number): number | undefined {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 && value <= max ? value : undefined;
}

/** A push's `widget`, validated as the glance it is plus its two counts and the tasks it names; undefined for anything else. */
export function parsePushWidget(
  raw: unknown, now: number,
): (Pick<WidgetReading, 'usage' | 'tasks' | 'waiting'> & { rows?: PushRow[] }) | undefined {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return;
  const usage = parseGlanceUsage(raw, now);
  const tasks = count((raw as Record<string, unknown>)['tasks'], 1_000_000);
  const waiting = count((raw as Record<string, unknown>)['waiting'], tasks ?? 0);
  if (!usage || tasks === undefined || waiting === undefined) return;
  const rows = parsePushRows((raw as Record<string, unknown>)['rows'], tasks, waiting);
  return { usage, tasks, waiting, ...(rows && { rows }) };
}

function parseReading(text: string | null, now: number): WidgetReading | undefined {
  if (!text) return;
  try {
    const value = JSON.parse(text) as Partial<WidgetReading> | null;
    if (!value || typeof value.pairedAt !== 'string' || typeof value.at !== 'number' || !Number.isFinite(value.at)) return;
    const parsed = parsePushWidget({ ...value.usage, tasks: value.tasks, waiting: value.waiting }, now);
    if (!parsed) return;
    const rows = Array.isArray(value.rows) && typeof value.rowsAt === 'number' && value.rows.every(isRow)
      ? { rows: value.rows.slice(0, Math.min(READING_ROWS, parsed.tasks)), rowsAt: value.rowsAt } : {};
    const { usage, tasks, waiting } = parsed;
    return { pairedAt: value.pairedAt, at: value.at, usage, tasks, waiting, ...rows };
  } catch {
    return;
  }
}

/** The readings in the phone's keychain, one per computer (a few hundred bytes, and its task rows). */
export function createWidgetReadings(store: SecretStore) {
  let swept = false;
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
      if (!swept) {
        swept = true;
        void store.deleteItemAsync(OLD_ROWS_KEY).catch(() => undefined);
      }
      return setSecretItem(store, PREFIX + id, JSON.stringify(reading));
    },
    forget(id: string): Promise<void> {
      return store.deleteItemAsync(PREFIX + id);
    },
  };
}

export type WidgetReadings = ReturnType<typeof createWidgetReadings>;
export const widgetReadings = createWidgetReadings(SecureStore);

/**
 * The widget from the readings alone: the computers with a fresh reading of their current day count as connected and add
 * their cost, limits, task counts and task rows (MC-567). A computer whose rows are unknown adds only its counts. Null when no computer has a fresh reading (the kept widget then stays, MC-432).
 */
export function widgetFromReadings(
  paired: { id: string; name: string; pairedAt: string }[],
  readings: Record<string, WidgetReading | undefined>,
  now: number,
  showNames = false,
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
  const rows = counted.flatMap((r) => r.rows ?? []);
  snapshot.tasks = [...rows.filter((row) => row.waiting), ...rows.filter((row) => !row.waiting)]
    .slice(0, WIDGET_TASKS)
    // Names kept from before they were switched off are never drawn.
    .map((row) => showNames ? row : { ...row, title: null, host: null });
  return snapshot;
}

/** The open app's readings, kept beside the pushed ones: each computer that answered with its usage, its task counts and rows. */
export function appReadings(summary: GlanceSummary, names?: RowNames): Record<string, WidgetReading> {
  const found: Record<string, WidgetReading> = {};
  for (const host of summary.hosts) {
    if (!host.state || !host.usage) continue;
    // In the summary's order, which is the order the widget draws.
    const tasks = summary.tasks.filter((task) => task.hostId === host.id);
    // The rows carry their own steps; the glance's list would only fill the keychain.
    const { steps: _steps, ...usage } = host.usage;
    found[host.id] = {
      pairedAt: host.pairedAt, at: host.checkedAt, usage,
      tasks: tasks.length, waiting: tasks.filter((task) => task.waiting).length,
      ...(names?.salt && {
        rows: tasks.slice(0, READING_ROWS).map((task) => widgetTask(names.salt, task, names.showNames)), rowsAt: host.checkedAt,
      }),
    };
  }
  return found;
}

const RESAVE_MS = 5 * 60_000;

/** Saves the app's readings; an unchanged one at most every five minutes (only to move its time on). */
export function readingSaver(readings: WidgetReadings) {
  const kept = new Map<string, { content: string; at: number }>();
  return (found: Record<string, WidgetReading>): Promise<void> => Promise.all(Object.entries(found).map(([id, reading]) => {
    const content = JSON.stringify({ ...reading, at: 0, rowsAt: 0, usage: { ...reading.usage, measuredAt: 0 } });
    const last = kept.get(id);
    if (last && last.content === content && reading.at - last.at < RESAVE_MS) return Promise.resolve();
    kept.set(id, { content, at: reading.at });
    return readings.save(id, reading).catch(() => { kept.delete(id); });
  })).then(() => undefined);
}

export const saveAppReadings = readingSaver(widgetReadings);

/**
 * MC-567: the rows a push's reading keeps. The push says which tasks run or wait; their names, when shown, come from the rows
 * the phone read itself (the open app or a refresh). A push without rows (an older computer, or no room in the message) keeps
 * the ones before it while they are fresh and its counts still match them.
 */
function pushedRows(
  host: { id: string; name: string; pairedAt: string },
  parsed: { tasks: number; waiting: number; rows?: PushRow[] },
  kept: WidgetReading | undefined,
  now: number,
  { salt, showNames }: RowNames,
): Pick<WidgetReading, 'rows' | 'rowsAt'> {
  const known = kept?.rows ?? [];
  if (!parsed.rows || !salt) {
    const same = kept?.rows && kept.rowsAt !== undefined && kept.rowsAt <= now + 60_000 && now - kept.rowsAt < READING_FRESH_MS &&
      kept.tasks === parsed.tasks && kept.waiting === parsed.waiting;
    return same ? { rows: known, rowsAt: kept.rowsAt } : {};
  }
  const place = new Map(known.map((row, index) => [row.key, index]));
  const rows = parsed.rows.map((task): WidgetRow => {
    const row = widgetTask(salt, {
      kind: task.kind, id: task.id, waiting: task.waiting, title: task.id, at: 0, step: task.step, total: task.total,
      hostId: host.id, hostName: host.name, pairedAt: host.pairedAt,
    }, showNames);
    const before = showNames ? known[place.get(row.key) ?? -1] : undefined;
    return before ? { ...row, title: before.title, host: before.host } : row;
  });
  // Rows already on the widget keep their order.
  rows.sort((a, b) => Number(b.waiting) - Number(a.waiting) || (place.get(a.key) ?? READING_ROWS) - (place.get(b.key) ?? READING_ROWS));
  return { rows, rowsAt: now };
}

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
  names: RowNames,
  readings: WidgetReadings = widgetReadings,
  write: (snapshot: WidgetSnapshot) => Promise<void> = updateWidget,
): Promise<void> {
  const host = paired.find((entry) => entry.id === storageId);
  const parsed = parsePushWidget(raw, now);
  if (!host || !parsed) return;
  // Alerts and live updates leave the computer from separate tasks and may arrive out of order: a summary the computer
  // measured before the one already kept is stale and changes nothing.
  const kept = (await readings.load([storageId], now))[storageId];
  const before = kept?.pairedAt === host.pairedAt ? kept : undefined;
  if (before && parsed.usage.measuredAt < before.usage.measuredAt) return;
  await readings.save(storageId, {
    pairedAt: host.pairedAt, at: now, usage: parsed.usage, tasks: parsed.tasks, waiting: parsed.waiting,
    ...pushedRows(host, parsed, before, now, names),
  });
  if (!background) return;
  const snapshot = widgetFromReadings(paired, await readings.load(paired.map((entry) => entry.id), now), now, names.showNames);
  if (snapshot) await write(snapshot);
}
