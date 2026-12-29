import { hmac } from '@noble/hashes/hmac.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { toBase64Url, utf8Encode } from '@/api/relay/crypto';
import type {
  GlanceUsage, MobileBots, MobileLoops, MobileSessionSummary, MobileState, Provider,
} from '@/api/types';
import { attentionOf } from '@/lib/dashboard';
import { redactNotificationText } from '@/lib/push/redact';

type Model = GlanceUsage['models'][number];
type Quota = GlanceUsage['quotas'][number];

const PROVIDERS: ReadonlySet<string> = new Set<Provider>(['claude', 'codex', 'gemini', 'opencode', 'pi', 'hermes']);
const GROUPS = new Set(['Gemini', 'Claude + GPT', 'Sonnet']);

function dateMs(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value > 0 && value <= 253402300799999;
}

/** MC-431: a cost in USD the phone will show: finite, not negative and below a billion. */
function usd(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 && value < 1e9;
}

function text(value: unknown, max = 128): value is string {
  return typeof value === 'string' && value.trim().length > 0 && value.length <= max && !/[\x00-\x1f\x7f]/.test(value);
}

/** Reject likely credentials and opaque account IDs even on hosts that do not sanitize their own labels. */
export function safeLabel(value: string): boolean {
  return !/(?:[a-f\d]{24,}|\b[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12}\b)/i.test(value) &&
    redactNotificationText(value) === value;
}

/** MC-570: a plan's place, both whole and in order; anything else is no plan. */
export function planSteps(step: unknown, total: unknown): { step: number; total: number } | undefined {
  return typeof step === 'number' && typeof total === 'number' && Number.isSafeInteger(step) && Number.isSafeInteger(total) &&
    step >= 1 && step <= total && total <= 9_999 ? { step, total } : undefined;
}

/** The glance's `steps`; an entry the phone cannot read costs that task its bar and nothing else. */
function parseSteps(raw: unknown): NonNullable<GlanceUsage['steps']> {
  if (!Array.isArray(raw)) return [];
  return raw.slice(0, 256).flatMap((entry): [string, number, number][] => {
    if (!Array.isArray(entry)) return [];
    const [id, step, total] = entry as unknown[];
    const plan = planSteps(step, total);
    return plan && typeof id === 'string' && id && id.length <= 128 ? [[id, plan.step, plan.total]] : [];
  });
}

/** Only the fields explicitly listed here reach the UI. A malformed count is unknown, never a made-up zero. */
export function parseGlanceUsage(raw: unknown, now = Date.now()): GlanceUsage | undefined {
  if (!raw || typeof raw !== 'object') return;
  const { version, day, timeZone, measuredAt, todayUntil, models, quotaState, quotas, weekCostUsd } = raw as Partial<GlanceUsage>;
  if (version !== 1 || !text(day, 10) || !/^\d{4}-\d{2}-\d{2}$/.test(day) || !text(timeZone, 80) ||
      !/^[a-zA-Z0-9_+/:-]+$/.test(timeZone) || !Number.isFinite(Date.parse(day)) ||
      new Date(day).toISOString().slice(0, 10) !== day ||
      !dateMs(measuredAt) || measuredAt > now + 300_000 || !dateMs(todayUntil) || todayUntil <= measuredAt ||
      todayUntil <= now || todayUntil - measuredAt > 27 * 3_600_000 || !Array.isArray(models) || models.length > 128 ||
      !Array.isArray(quotas) || quotas.length > 48 ||
      (quotaState !== 'private' && quotaState !== 'unavailable' && quotaState !== 'shared')) return;

  if (weekCostUsd !== undefined && (!Array.isArray(weekCostUsd) || weekCostUsd.length !== 7 || !weekCostUsd.every(usd))) return;
  const clean: GlanceUsage = { version, day, timeZone, measuredAt, todayUntil, models: [], quotaState, quotas: [] };
  if (weekCostUsd) clean.weekCostUsd = [...weekCostUsd];
  const steps = parseSteps((raw as Partial<GlanceUsage>).steps);
  if (steps.length) clean.steps = steps;
  const seen = new Set<string>();
  for (const row of models) {
    if (!row || !PROVIDERS.has(row.provider) || !Number.isSafeInteger(row.tokens) || row.tokens < 0 ||
        (row.costUsd !== undefined && !usd(row.costUsd))) return;
    const cost = row.costUsd ?? 0;
    // An alias the host let through but this phone would not show is counted under its provider, as the host
    // folds the labels it rejects itself, so one odd alias never drops every computer's total.
    const shown = text(row.model, 80) && safeLabel(row.model) &&
      /^[A-Za-z0-9][A-Za-z0-9._+ -]*(?:\/[A-Za-z0-9._+ -]+)?$/.test(row.model) && !row.model.includes('..');
    const model = shown ? row.model : row.provider;
    const key = row.provider + '|' + model;
    if (seen.has(key)) {
      // Two shown rows under one name break the wire. A folded alias joins its provider's row.
      if (shown && row.model !== row.provider) return;
      const into = clean.models.find((m) => m.provider === row.provider && m.model === model)!;
      into.tokens = Math.min(Number.MAX_SAFE_INTEGER, into.tokens + row.tokens);
      if (cost) into.costUsd = (into.costUsd ?? 0) + cost;
      continue;
    }
    seen.add(key);
    clean.models.push({ provider: row.provider, model, tokens: row.tokens, ...(cost ? { costUsd: cost } : {}) });
  }
  if (quotaState === 'shared') {
    for (const row of quotas) {
      if (!row || !PROVIDERS.has(row.provider) || (row.group !== row.provider && !GROUPS.has(row.group)) ||
          !text(row.period, 24) || !/^[1-9]\d{0,5}[hmd]$/.test(row.period) ||
          !dateMs(row.measuredAt) || row.measuredAt > now + 300_000 || (row.resetsAt !== undefined && !dateMs(row.resetsAt)) ||
          !Number.isFinite(row.usedPercent) || row.usedPercent < 0 || row.usedPercent > 100) continue;
      const { provider, group, period, usedPercent, measuredAt, resetsAt } = row;
      clean.quotas.push({ provider, group, period, usedPercent, measuredAt, resetsAt });
    }
  }
  return clean;
}

export interface GlanceHost {
  id: string;
  name: string;
  pairedAt: string;
  /** Phone time of the last confirmed state, including a successful poll with unchanged revision. */
  checkedAt: number;
  /** Only an authorized, responding host supplies state. Offline hosts contribute no values. */
  state?: MobileState;
  bots?: MobileBots;
  loops?: MobileLoops;
  usage?: GlanceUsage;
  unsupported?: boolean;
  revoked?: boolean;
  /** A missing task is conclusive only after all advertised activity lists have caught up. */
  tasksReady?: boolean;
}

export interface GlanceTask {
  hostId: string;
  hostName: string;
  pairedAt: string;
  kind: 'session' | 'bot' | 'loop';
  id: string;
  title: string;
  /** Who does the task on the home screen: a name the user chose (pane, bot or workspace), never a prompt's words. */
  widgetTitle?: string;
  /** MC-458: what the task does (its request title or loop title), shown only after opting in and through `label()`. */
  doing?: string;
  waiting: boolean;
  /** MC-570: the plan's step in progress and how many there are, when the task's pane has a plan. */
  step?: number;
  total?: number;
  at: number;
}

function time(value: string | undefined | null): number {
  return (value && Date.parse(value)) || 0;
}

export function quotaAge(quota: Quota, now: number): 'fresh' | 'stale' | 'expired' {
  const elapsed = now - quota.measuredAt;
  if ((quota.resetsAt !== undefined && now >= quota.resetsAt) || elapsed >= 60 * 60_000) return 'expired';
  return elapsed >= 15 * 60_000 ? 'stale' : 'fresh';
}

function canShow(session: MobileSessionSummary): boolean {
  return session.kind === 'claude' && !session.terminal;
}

/**
 * A name the user gave a pane. A delegated child's fixed title is its task text and a usage-limit continuation keeps its
 * source's title, both prompts, so neither names a widget row.
 */
function namedTitle(session: MobileSessionSummary): string | undefined {
  return session.titleMode === 'fixed' && !session.parentSessionId && !session.continuedFrom ? session.title : undefined;
}

/** Use the source pane only once. A loop takes precedence over its bot, then comes the plain conversation. */
export function hostTasks(host: GlanceHost): GlanceTask[] {
  const { state } = host;
  if (!state) return [];
  const source = { hostId: host.id, hostName: host.name, pairedAt: host.pairedAt };
  const workspaces = new Set(state.workspaces.map((w) => w.id));
  // MC-430: a row with no name of its own goes by its workspace's name, which the user chose (never a request's text).
  const workspaceName = new Map(state.workspaces.map((w) => [w.id, w.name]));
  const panes = new Map(state.sessions
    .filter((s) => workspaces.has(s.workspaceId) && canShow(s))
    .map((s) => [s.id, s]));
  const rows = new Map<string, GlanceTask>();
  const plans = new Map((host.usage?.steps ?? []).map(([id, step, total]) => [id, { step, total }]));
  for (const session of panes.values()) {
    const waiting = attentionOf(session) > 0;
    if (!waiting && session.status !== 'running') continue;
    rows.set(session.id, {
      ...source, kind: 'session', id: session.id, title: session.title, waiting,
      widgetTitle: namedTitle(session) ?? workspaceName.get(session.workspaceId),
      doing: namedTitle(session) === session.title ? undefined : session.title,
      at: time(waiting ? session.attention?.at : undefined) || time(session.updatedAt),
    });
  }
  for (const bot of host.bots?.bots ?? []) {
    if ((bot.kind === 'workspace' && !bot.workspaceId) || (bot.workspaceId && !workspaces.has(bot.workspaceId))) continue;
    const pane = rows.get(bot.id);
    const waiting = bot.state === 'needsYou' || !!pane?.waiting;
    if (!waiting && bot.state !== 'working' && !pane) continue;
    rows.set(bot.id, {
      ...source, kind: 'bot', id: bot.id, title: bot.handle, widgetTitle: bot.handle, waiting,
      doing: pane?.doing,
      at: pane?.at || time(bot.home?.recent[0]?.at) || time(bot.report?.at),
    });
  }
  for (const loop of host.loops?.enabled ? host.loops.loops : []) {
    if (loop.readOnly || loop.computer || loop.completedAt || !workspaces.has(loop.workspaceId) ||
        (loop.state !== 'running' && loop.state !== 'paused')) continue;
    const pane = rows.get(loop.paneId);
    // A loop's pane is titled from its goal (fixed by the host), so the widget shows its workspace instead.
    rows.set(loop.paneId || 'loop|' + loop.id, {
      ...source, kind: 'loop', id: loop.id, title: loop.title,
      widgetTitle: workspaceName.get(loop.workspaceId),
      doing: loop.title,
      waiting: loop.state === 'paused' || !!pane?.waiting,
      at: pane?.at || time(loop.activeAt) || time(loop.startedAt),
    });
  }
  // The rows are keyed by their pane, which is what a plan belongs to.
  return [...rows].map(([pane, row]) => ({ ...row, ...plans.get(pane) }));
}

/** A widget can outlive its pairing. Bind the link to its installation and pairing, and recheck the target in-app. */
export function taskKey(salt: string, task: GlanceTask): string {
  const id = JSON.stringify(['glance-v1', task.hostId, task.pairedAt, task.kind, task.id]);
  return toBase64Url(hmac(sha256, utf8Encode(salt), utf8Encode(id)));
}

/** An unknown or expired device must not turn a partial total into a total labelled "today". */
export function combinedTokens(hosts: GlanceHost[], now: number) {
  const first = hosts[0]?.usage;
  if (!first) return;
  const models = new Map<string, Model>();
  let tokens = 0;
  // MC-431: a cost is known only when every computer sent one; an older host's missing figure is not a zero.
  let cost: number | null = 0;
  let week: number[] | null = [0, 0, 0, 0, 0, 0, 0];
  let todayUntil = first.todayUntil;
  for (const { usage } of hosts) {
    if (!usage || usage.day !== first.day || usage.timeZone !== first.timeZone || usage.todayUntil <= now) return;
    todayUntil = Math.min(todayUntil, usage.todayUntil);
    const days = usage.weekCostUsd;
    if (!days) cost = week = null;
    else if (week) week = week.map((sum, i) => sum + (days[i] ?? 0));
    for (const row of usage.models) {
      const key = JSON.stringify([row.provider, row.model]);
      tokens += row.tokens;
      if (!Number.isSafeInteger(tokens)) return;
      if (cost !== null) cost += row.costUsd ?? 0;
      const before = models.get(key);
      const spent = (row.costUsd ?? 0) + (before?.costUsd ?? 0);
      models.set(key, { ...row, tokens: row.tokens + (before?.tokens ?? 0), ...(spent ? { costUsd: spent } : {}) });
    }
  }
  // Each model's cost is rounded to cents on its host, the day's total once; the headline uses the total so it matches
  // today's bar in the week.
  if (cost !== null && week) cost = Math.round((week[week.length - 1] ?? 0) * 100) / 100;
  return {
    // MC-434: the computers' shared zone, so the widget counts their later midnights in their calendar.
    tokens, todayUntil, timeZone: first.timeZone, cost, week,
    models: [...models.values()].sort((a, b) => (b.costUsd ?? 0) - (a.costUsd ?? 0) || b.tokens - a.tokens),
  };
}

/** There is no cross-host account identifier. Preserve the source of each account limit and its own observation time. */
export function hostQuotas(usage: GlanceUsage | undefined): Quota[] {
  if (usage?.quotaState !== 'shared') return [];
  const latest = new Map<string, Quota>();
  for (const quota of usage.quotas) {
    const key = JSON.stringify([quota.provider, quota.group, quota.period]);
    if ((latest.get(key)?.measuredAt ?? 0) < quota.measuredAt) latest.set(key, quota);
  }
  return [...latest.values()];
}

export function summarize(hosts: GlanceHost[], now: number) {
  const online = hosts.filter((host) => host.state);
  const tasks = online.flatMap(hostTasks).sort((a, b) =>
    Number(b.waiting) - Number(a.waiting) ||
    (a.waiting ? (a.at || Infinity) - (b.at || Infinity) : b.at - a.at) ||
    a.hostId.localeCompare(b.hostId) || a.id.localeCompare(b.id));
  const needsAttention = tasks.filter((task) => task.waiting).length;
  const updatedAt = (online.length ? online : hosts).reduce((latest, host) => Math.max(latest, host.checkedAt), 0);
  const counts = combinedTokens(online, now);
  const quotas = online.flatMap((host) => hostQuotas(host.usage).map((q) => ({ ...q, hostId: host.id })));
  return { hosts, updatedAt, connected: online.length, tasks, needsAttention, counts, quotas };
}

export type GlanceSummary = ReturnType<typeof summarize>;
