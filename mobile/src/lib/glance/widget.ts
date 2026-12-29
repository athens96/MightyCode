import { requireOptionalNativeModule } from 'expo';
import { modelLabel } from '@/lib/model-label';
import { providerLabel } from '@/theme';
import { planSteps, quotaAge, safeLabel, taskKey, type GlanceSummary } from './model';

/** The only data shared with the iOS extension and Android provider. No host credentials or arbitrary deep links. */
export interface WidgetSnapshot {
  version: 1;
  updatedAt: number;
  connected: number;
  totalHosts: number;
  active: number;
  needsAttention: number;
  tokens: number | null;
  /** MC-431: today's cost in USD, shown before tokens; null when a computer sent none (an older host). */
  cost: number | null;
  /** MC-431: the last seven days' cost in USD, the oldest first and today last. */
  week: number[] | null;
  todayUntil?: number;
  /** MC-434: the computers' time zone (IANA, or "UTC+09:00"), so the widget counts their later midnights in their calendar. */
  timeZone?: string;
  modelCount: number;
  models: { label: string; tokens: number; cost?: number }[];
  quotas: { label: string; period: string; usedPercent: number; measuredAt: number; resetsAt?: number }[];
  quotaState: 'shared' | 'private' | 'unavailable' | 'expired';
  /** `kind` names a row whose title is hidden ("Chat 1", "Bot 1"); it says nothing about the task itself. */
  tasks: {
    key: string; kind: 'session' | 'bot' | 'loop'; title: string | null; host: string | null; waiting: boolean;
    /** MC-570: the plan's step in progress (1-based) and how many there are; both or neither. */
    step?: number; total?: number;
  }[];
}

/** The most task rows a widget snapshot carries (a tall Android widget shows up to this many). */
export const WIDGET_TASKS = 5;

/** Whole cents, so the widget never shows float noise. */
function cents(usd: number): number {
  return Math.round(usd * 100) / 100;
}

function label(value: string | undefined, max = 64): string | null {
  if (!value || value.length > 256 || /[\/\\@:=\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]/.test(value)) return null;
  if (!safeLabel(value)) return null;
  const clean = value.trim().replace(/\s+/g, ' ');
  return clean.slice(0, max).replace(/[\ud800-\udbff]$/, '') || null;
}

/**
 * Whether a fresh snapshot may replace the widget's last one. On a cold start no computer has answered yet, and writing
 * "0 connected" then would erase the last confirmed numbers. Wait until one computer answers or every paired one has a
 * settled reachability (online, offline, unreachable relay or a revoked pairing). With nothing paired, write.
 */
export function widgetSettled(summary: GlanceSummary, reachability: (string | undefined)[]): boolean {
  return summary.connected > 0 || reachability.every((r) => r !== undefined && r !== 'unknown' && r !== 'checking');
}

/** What the widget was last written for: the paired computers and whether names were shown. */
export interface WidgetScope { hosts: string[]; showNames: boolean }

/**
 * MC-432: whether to write now. With every computer asleep a fresh snapshot carries no numbers, and writing it would replace
 * the kept values (shown with their day and age) with a blank widget, e.g. when a tap on the widget opens the app. Keep the
 * last snapshot then, unless the pairings or the name setting changed since it was written in this run (a removed computer
 * or hidden names must not linger).
 */
export function widgetShouldWrite(
  summary: GlanceSummary,
  reachability: (string | undefined)[],
  scope: WidgetScope,
  written: WidgetScope | null,
): boolean {
  if (!widgetSettled(summary, reachability)) return false;
  if (summary.connected > 0 || !summary.hosts.length) return true;
  return !!written && (written.showNames !== scope.showNames ||
    written.hosts.length !== scope.hosts.length || written.hosts.some((id, i) => id !== scope.hosts[i]));
}

/**
 * MC-458: a row reads as what its task does (its request or loop title), and who does it (the pane's, bot's or
 * workspace's name) moves to the line under it with the computer. Both only after opting in, each through `label()`;
 * a filtered or missing "what" leaves the name as the title, as before.
 */
export function widgetTask(salt: string, task: GlanceSummary['tasks'][number], showNames: boolean): WidgetSnapshot['tasks'][number] {
  const name = showNames && task.widgetTitle !== task.id ? label(task.widgetTitle) : null;
  const host = showNames && task.hostName !== task.hostId ? label(task.hostName) : null;
  const doing = showNames && task.doing !== task.id ? label(task.doing) : null;
  const what = doing && doing !== name ? doing : null;
  return {
    key: taskKey(salt, task), kind: task.kind, waiting: task.waiting,
    title: what ?? name,
    host: what && name ? label(host ? `${name} · ${host}` : name) ?? host : host,
    ...planSteps(task.step, task.total),
  };
}

export function widgetSnapshot(
  summary: GlanceSummary,
  salt: string,
  showNames: boolean,
  now: number,
): WidgetSnapshot | null {
  const { hosts, updatedAt, connected, tasks, needsAttention, counts, quotas } = summary;
  if (!hosts.length) return null;

  const current = quotas.filter((q) => quotaAge(q, now) !== 'expired')
    .sort((a, b) => Number(b.period === '5h') - Number(a.period === '5h') || b.usedPercent - a.usedPercent);
  // Prefer the short period and a second provider. Distinct sources are never combined.
  const rows: WidgetSnapshot['quotas'] = [];
  const first = current[0];
  const second = current.find((q) => q.provider !== first?.provider) ?? current[1];
  for (const q of [first, second]) {
    if (!q) continue;
    const source = hosts.findIndex((h) => h.id === q.hostId);
    const suffix = current.some((x) => x.provider === q.provider && x.hostId !== q.hostId) ? ` · ${source + 1}` : '';
    const provider = label((q.group === q.provider ? providerLabel(q.provider) : q.group) + suffix);
    const period = label(q.period, 24);
    if (!provider || !period) continue;
    rows.push({ label: provider, period, usedPercent: q.usedPercent, measuredAt: q.measuredAt, resetsAt: q.resetsAt });
  }
  const models: WidgetSnapshot['models'] = [];
  for (const model of counts?.models ?? []) {
    const slug = model.model.split('/').pop();
    const name = (slug && label(modelLabel(slug))) || label(providerLabel(model.provider));
    if (name) models.push({ label: name, tokens: model.tokens, ...(model.costUsd ? { cost: cents(model.costUsd) } : {}) });
    if (models.length === 2) break;
  }
  return {
    version: 1, updatedAt, connected, totalHosts: hosts.length, active: tasks.length, needsAttention,
    tokens: counts?.tokens ?? null, todayUntil: counts?.todayUntil, timeZone: counts?.timeZone,
    cost: counts && counts.cost !== null ? cents(counts.cost) : null,
    week: counts?.week ? counts.week.map(cents) : null,
    modelCount: counts?.models.length ?? 0, models,
    quotas: rows,
    quotaState: rows.length ? 'shared' : quotas.length && !current.length ? 'expired' :
      hosts.some((h) => h.usage?.quotaState === 'private') ? 'private' : 'unavailable',
    tasks: salt ? tasks.slice(0, WIDGET_TASKS).map((task) => widgetTask(salt, task, showNames)) : [],
  };
}

interface WidgetBridge {
  setHomeWidget?(json: string | null): Promise<boolean>;
}

function nativeWidget(): WidgetBridge | null {
  try {
    return requireOptionalNativeModule<WidgetBridge>('MightyLiveProgress');
  } catch {
    return null;
  }
}

/** Serialize writes and skip superseded payloads. A late response can never restore a removed host or hidden title. */
export function widgetWriter(bridge: WidgetBridge | null) {
  let current: string | null | undefined;
  let at = 0;
  let latest: string | null | undefined;
  let queue = Promise.resolve();
  return (snapshot: WidgetSnapshot | null): Promise<void> => {
    if (!bridge?.setHomeWidget) return queue;
    const json = snapshot && JSON.stringify(snapshot);
    // Keep widgets current without burning WidgetKit reloads on every ten-second long-poll heartbeat.
    const content = snapshot && JSON.stringify({ ...snapshot, updatedAt: 0 });
    latest = json;
    queue = queue.then(async () => {
      const elapsed = (snapshot?.updatedAt ?? 0) - at;
      if (latest !== json || (current === content && elapsed >= 0 && elapsed < 60_000)) return;
      if (await bridge.setHomeWidget?.(json)) {
        current = content;
        at = snapshot?.updatedAt ?? 0;
      } else current = undefined;
    }).catch(() => { current = undefined; });
    return queue;
  };
}

export const updateWidget = widgetWriter(nativeWidget());
