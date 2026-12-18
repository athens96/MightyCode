// MC-107: the phone's 봇 tab rules, mirrored from the desktop's (native/windows/web/src/shell/botTab.ts `groupByKind`, `botState`,
// `statusLine`): every bot grouped by kind (독립 봇, then 워크스페이스 봇), each group in state order (needs you, working, idle,
// asleep) so a bot waiting for the person stands at the top, with one line saying what it is doing. Pure.
import type {
  BotReportStatus,
  BotRunPhase,
  BotState,
  MobileBot,
  MobileBotApproval,
  MobileBotReport,
  MobileBotReportItem,
  MobileBotHome,
  MobileBotMetrics,
  MobileBotRun,
  MobileBots,
  MobileRerunPreview,
} from '@/api/types';
import { parseOnceDraft, parseOnceRequest } from '@/lib/bot-once';
import { byActivity } from '@/lib/bot-report-view';
import type { Tone } from '@/lib/status-tone';

export const BOT_STATES: readonly BotState[] = ['needsYou', 'working', 'idle', 'asleep'];
export type BotKind = MobileBot['kind'];

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

/** The state word under the desktop's own keys (`bot.sidebar.state.*`), literal so the locale checker sees each one. */
export const BOT_STATE_KEYS: Record<BotState, string> = {
  needsYou: 'bot.sidebar.state.needsYou',
  working: 'bot.sidebar.state.working',
  idle: 'bot.sidebar.state.idle',
  asleep: 'bot.sidebar.state.asleep',
};

/** A report's status word (`bot.report.status.*`). */
export const REPORT_STATUS_KEYS: Record<BotReportStatus, string> = {
  ok: 'bot.report.status.ok',
  report: 'bot.report.status.report',
  needs: 'bot.report.status.needs',
  failed: 'bot.report.status.failed',
};

/** The dot's tone for a bot's state: waiting amber, working blue, idle neutral, asleep grey. */
export function botTone(state: BotState): Tone {
  switch (state) {
    case 'needsYou':
      return 'wait';
    case 'working':
      return 'run';
    case 'asleep':
      return 'stop';
    case 'idle':
      return 'idle';
  }
}

/** The dot's tone for a report: nothing to do done-green, a report blue, needs amber, failed red. */
export function reportTone(status: BotReportStatus): Tone {
  switch (status) {
    case 'ok':
      return 'done';
    case 'needs':
      return 'wait';
    case 'failed':
      return 'err';
    case 'report':
      return 'run';
  }
}

/** The bots in state order, the order given kept within a state. */
export function inStateOrder(bots: readonly MobileBot[]): MobileBot[] {
  return BOT_STATES.flatMap((state) => bots.filter((bot) => bot.state === state));
}

/** The 봇 tab's grouping: the independent bots first, then the workspace bots, each in state order; empty groups left out. */
export function groupByKind(bots: readonly MobileBot[]): { kind: BotKind; bots: MobileBot[] }[] {
  return [
    { kind: 'independent' as const, bots: inStateOrder(bots.filter((bot) => bot.kind !== 'workspace')) },
    { kind: 'workspace' as const, bots: inStateOrder(bots.filter((bot) => bot.kind === 'workspace')) },
  ].filter((group) => group.bots.length > 0);
}

/**
 * The one line under a bot's name: why it waits, what it is on, that it sleeps, its next run (`at` already in words), else where it
 * works (its pane's title, or 독립).
 */
export function statusLine(bot: MobileBot, nextRun: string | undefined, t: Translate): string {
  switch (bot.state) {
    case 'needsYou':
      return bot.detail || t('bot.sidebar.line.needsYou');
    case 'working':
      return bot.detail || t('bot.sidebar.line.working');
    case 'asleep':
      return t('bot.sidebar.asleep');
    case 'idle':
      if (nextRun) return bot.nextJob ? t('bot.sidebar.nextRunJob', { at: nextRun, name: bot.nextJob }) : t('bot.sidebar.nextRun', { at: nextRun });
      return bot.kind === 'workspace' ? (bot.title ?? '') : t('bot.sidebar.independent');
  }
}

/** A time in words, as the desktop's 봇 tab says a next run: the clock today, else the day and the clock. */
export function timeWords(iso: string | undefined, now: Date, locale?: string, say?: Translate): string | undefined {
  if (!iso) return undefined;
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return undefined;
  const clock = at.toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit', hour12: false });
  const sameDay = at.getFullYear() === now.getFullYear() && at.getMonth() === now.getMonth() && at.getDate() === now.getDate();
  // MC-183: with `say`, a person's words: today, tomorrow, the weekday within the week.
  if (say) {
    const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
    const ahead = Math.round((day(at) - day(now)) / 86_400_000);
    if (ahead === 0) return say('bot.time.today', { time: clock });
    if (ahead === 1) return say('bot.time.tomorrow', { time: clock });
    if (ahead > 1 && ahead < 7) return say('bot.time.weekday', { day: at.toLocaleDateString(locale, { weekday: 'long' }), time: clock });
  }
  if (sameDay) return clock;
  return `${at.toLocaleDateString(locale, { month: 'numeric', day: 'numeric' })} ${clock}`;
}

/** MC-183: a window's figures in one line (the desktop's `metricsLine`). */
export function metricsWords(m: MobileBotMetrics, t: Translate): string {
  if (m.runs === 0 && m.quiet === 0) return t('botHome.metrics.none');
  return [
    t('botHome.metrics.runs', { count: m.runs }),
    m.successPercent !== undefined ? t('botHome.metrics.success', { percent: m.successPercent }) : '',
    t('botHome.metrics.quiet', { count: m.quiet }),
    t('botHome.metrics.interventions', { count: m.interventions }),
    m.averageCost !== undefined ? t('botHome.metrics.average', { cost: '$' + m.averageCost.toFixed(2) }) : '',
  ]
    .filter(Boolean)
    .join(' · ');
}

/** How many things wait for the person on one host: the approvals and the bots waiting. */
export function waitingCount(bots: MobileBots | undefined): number {
  if (!bots) return 0;
  return bots.approvals.length + bots.bots.filter((bot) => bot.state === 'needsYou').length;
}

/** A bot's reports, the newest first (the payload's order). */
export function reportsOf(reports: readonly MobileBotReport[], handle: string): MobileBotReport[] {
  const key = handleKey(handle);
  return reports.filter((report) => handleKey(report.handle) === key);
}

/** A handle as the desktop compares it: no leading @, composed (NFC), without case. */
export function handleKey(handle: string): string {
  return handle.trim().replace(/^@+/, '').normalize('NFC').toLowerCase();
}

/** A link a phone may open: http(s) only (the host already sends only those). */
export function openableLink(url: string | undefined): string | undefined {
  return url && /^https?:\/\//i.test(url) ? url : undefined;
}

function text(value: unknown): string | undefined {
  return typeof value === 'string' ? value : undefined;
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

function record(value: unknown): Record<string, unknown> | undefined {
  return value !== null && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : undefined;
}

const STATES = new Set<string>(BOT_STATES);
const STATUSES = new Set<string>(['ok', 'report', 'needs', 'failed']);

function status(value: unknown): BotReportStatus {
  return typeof value === 'string' && STATUSES.has(value) ? (value as BotReportStatus) : 'report';
}

/** MC-442: a run's phase in the desktop bot home's own words (`botHome.phase.*`), literal so the locale checker sees each one. */
export const PHASE_KEYS: Record<BotRunPhase, string> = {
  accepted: 'botHome.phase.accepted',
  waitingTurn: 'botHome.phase.waitingTurn',
  running: 'botHome.phase.running',
  needsYou: 'botHome.phase.needsYou',
  done: 'botHome.phase.done',
  startFailed: 'botHome.phase.startFailed',
  failed: 'botHome.phase.failed',
  stopped: 'botHome.phase.stopped',
  skipped: 'botHome.phase.skipped',
};

/** MC-442: what a recent run's line says it is: the phase as the desktop says it, else the host's own word (an older host). */
export function runWord(run: MobileBotRun, t: Translate): string {
  const word = run.phase ? t(PHASE_KEYS[run.phase]) : run.word;
  return run.times > 1 ? `${word} ×${run.times}` : word;
}

function parseHome(value: unknown): MobileBotHome | undefined {
  const raw = record(value);
  if (!raw) return undefined;
  const num = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? v : undefined);
  const recent = list(raw.recent).flatMap((item) => {
    const run = record(item);
    const name = text(run?.name);
    if (!run || name === undefined) return [];
    const out: MobileBotRun = { name, state: text(run.state) ?? '', word: text(run.word) ?? '', at: text(run.at) ?? '', times: num(run.times) ?? 1 };
    const why = text(run.why);
    if (why) out.why = why;
    const phase = text(run.phase);
    if (phase && phase in PHASE_KEYS) out.phase = phase as BotRunPhase;
    if (run.budget === true) out.budget = true;
    return [out];
  });
  const metrics = list(raw.metrics).flatMap((item) => {
    const m = record(item);
    const days = num(m?.days);
    if (!m || days === undefined) return [];
    const out: MobileBotMetrics = { days, runs: num(m.runs) ?? 0, quiet: num(m.quiet) ?? 0, interventions: num(m.interventions) ?? 0 };
    const success = num(m.successPercent);
    if (success !== undefined) out.successPercent = success;
    const average = num(m.averageCost);
    if (average !== undefined) out.averageCost = average;
    return [out];
  });
  const upcoming = list(raw.upcoming).flatMap(item => {
    const job = record(item);
    const key = text(job?.key);
    const name = text(job?.name);
    if (!job || !key || !name || typeof job.enabled !== 'boolean') return [];
    return [{ key, name, enabled: job.enabled, own: job.own === true, kind: text(job.kind) ?? '', next: text(job.next) }];
  });
  const home: MobileBotHome = upcoming.length ? { recent, metrics, upcoming } : { recent, metrics };
  // MC-492: its one-time requests and the draft its chat waits on; an older host sends neither and nothing is drawn.
  if (Array.isArray(raw.once)) home.once = raw.once.flatMap((card) => parseOnceRequest(card) ?? []);
  const draft = parseOnceDraft(raw.onceDraft);
  if (draft) home.onceDraft = draft;
  return home;
}

function parseBot(value: unknown): MobileBot | undefined {
  const raw = record(value);
  const id = text(raw?.id);
  const handle = text(raw?.handle);
  if (!raw || !id || !handle) return undefined;
  const state = typeof raw.state === 'string' && STATES.has(raw.state) ? (raw.state as BotState) : 'idle';
  const report = record(raw.report);
  const bot: MobileBot = {
    id,
    handle,
    kind: raw.kind === 'workspace' ? 'workspace' : 'independent',
    state,
    asleep: raw.asleep === true,
    jobs: typeof raw.jobs === 'number' && Number.isFinite(raw.jobs) ? raw.jobs : 0,
    jobNames: list(raw.jobNames).filter((name): name is string => typeof name === 'string'),
  };
  const workspace = text(raw.workspace);
  if (workspace !== undefined) bot.workspace = workspace;
  const workspaceId = text(raw.workspaceId);
  if (workspaceId !== undefined) bot.workspaceId = workspaceId;
  const detail = text(raw.detail);
  if (detail) bot.detail = detail;
  const title = text(raw.title);
  if (title !== undefined) bot.title = title;
  const nextRun = text(raw.nextRun);
  if (nextRun) bot.nextRun = nextRun;
  const nextJob = text(raw.nextJob);
  if (nextJob) bot.nextJob = nextJob;
  if (raw.muted === true) bot.muted = true;
  const home = parseHome(raw.home);
  if (home) bot.home = home;
  if (report && text(report.id)) {
    bot.report = {
      id: text(report.id) ?? '',
      status: status(report.status),
      summary: text(report.summary) ?? '',
      at: text(report.at) ?? '',
      unread: report.unread === true,
    };
  }
  return bot;
}

function parseReport(value: unknown): MobileBotReport | undefined {
  const raw = record(value);
  const id = text(raw?.id);
  const handle = text(raw?.handle);
  if (!raw || !id || !handle) return undefined;
  const report: MobileBotReport = {
    id,
    handle,
    status: status(raw.status),
    summary: text(raw.summary) ?? '',
    items: list(raw.items).flatMap((item): MobileBotReportItem[] => {
      const line = record(item);
      const words = text(line?.text);
      if (!line || words === undefined) return [];
      const url = openableLink(text(line.url));
      if (url) return [{ text: words, url }];
      // MC-443: only the computer opens it; never a link in its place.
      return [line.onComputer === true ? { text: words, onComputer: true } : { text: words }];
    }),
    at: text(raw.at) ?? '',
    read: raw.read === true,
    unread: raw.unread === true,
    repeat: typeof raw.repeat === 'number' && raw.repeat > 0 ? raw.repeat : 1,
  };
  const pane = text(raw.pane);
  if (pane) report.pane = pane;
  const job = text(raw.job);
  if (job) report.job = job;
  const reason = text(raw.reason);
  if (reason) report.reason = reason;
  const eventUrl = openableLink(text(raw.eventUrl));
  if (eventUrl) report.eventUrl = eventUrl;
  if (typeof raw.costUsd === 'number') report.costUsd = raw.costUsd;
  if (typeof raw.seconds === 'number') report.seconds = raw.seconds;
  if (raw.rerun === true) report.rerun = true;
  return report;
}

function parseApproval(value: unknown): MobileBotApproval | undefined {
  const raw = record(value);
  const id = text(raw?.id);
  if (!raw || !id) return undefined;
  const approval: MobileBotApproval = {
    id,
    rule: text(raw.rule) ?? '',
    type: text(raw.type) ?? '',
    subject: text(raw.subject) ?? '',
    what: text(raw.what) ?? '',
    at: text(raw.at) ?? '',
  };
  const workspace = text(raw.workspace);
  const preview = text(raw.preview);
  if (preview) approval.preview = preview;
  if (workspace) approval.workspace = workspace;
  const title = text(raw.title);
  if (title) approval.title = title;
  const url = openableLink(text(raw.url));
  if (url) approval.url = url;
  return approval;
}

/** `GET /m1/bots` read defensively: anything malformed is dropped rather than drawn; approvals the oldest first. */
export function parseBots(value: unknown): MobileBots {
  const raw = record(value);
  const briefing = record(raw?.briefing);
  const at = briefing?.at;
  const rows = list(briefing?.rows).flatMap(value => {
    const row = record(value);
    const id = text(row?.id);
    const handle = text(row?.handle);
    const summary = text(row?.summary);
    return id && handle && summary ? [{id, handle, summary}] : [];
  });
  // MC-443: the newest activity first, as a newer computer sends them (an older one lists a result counted again where it first came).
  const reports = byActivity(list(raw?.reports).flatMap((r) => parseReport(r) ?? []));
  const approvals = list(raw?.approvals)
    .flatMap((a) => parseApproval(a) ?? [])
    .sort((a, b) => a.at.localeCompare(b.at));
  return {
    ...(typeof at === 'number' && Number.isFinite(new Date(at).getTime()) && rows.length ? { briefing: { at, rows } } : {}),
    protocol: typeof raw?.protocol === 'number' ? raw.protocol : 1,
    bots: list(raw?.bots).flatMap((b) => parseBot(b) ?? []),
    reports,
    approvals,
    unread: typeof raw?.unread === 'number' ? raw.unread : reports.filter((r) => r.unread).length,
    paused: raw?.paused === true,
  };
}

/** MC-441: the desktop's answer to `rerun-preview`, or undefined when it says nothing readable. */
export function parseRerunPreview(value: unknown): MobileRerunPreview | undefined {
  const raw = record(value);
  if (!raw) return undefined;
  const error = text(raw.error);
  const strings = (v: unknown) => list(v).filter((item): item is string => typeof item === 'string' && item.length > 0);
  if (error) return { name: '', what: '', same: false, changes: [], blocked: [], error };
  const what = text(raw.what);
  if (!what) return undefined;
  const out: MobileRerunPreview = { name: text(raw.name) ?? '', what, same: raw.same === true, changes: strings(raw.changes), blocked: strings(raw.blocked) };
  for (const key of ['workspace', 'folder', 'subject', 'version'] as const) {
    const value = text(raw[key]);
    if (value) out[key] = value;
  }
  return out;
}

/** MC-441: what the phone asks before a 다시 실행: the job, where, what it does, what changed or blocks it, and the button's words
 *  (none while something blocks it, so nothing can run). Without a preview (a desktop too old to give one) it still asks, naming the
 *  job alone. An `error` says why there is nothing to run again. */
export interface RerunAsk {
  title: string;
  description: string;
  confirmLabel?: string;
  error?: string;
}

export function rerunAsk(preview: MobileRerunPreview | undefined, report: Pick<MobileBotReport, 'job' | 'summary'>, t: Translate): RerunAsk {
  const title = t('bot.report.rerunCheck');
  if (!preview) {
    return { title, description: `${t('bot.report.rerunJob')}: ${report.job ?? report.summary}`, confirmLabel: t('bot.report.rerun') };
  }
  if (preview.error) return { title, description: preview.error, error: preview.error };
  const lines = [
    `${t('bot.report.rerunJob')}: ${[preview.name, preview.workspace].filter(Boolean).join(' · ')}`,
    ...(preview.subject ? [`${t('bot.report.rerunSubject')}: ${preview.subject}`] : []),
    `${t('automation.approvals.what')}: ${preview.what}`,
    ...(preview.folder ? [`${t('bot.report.rerunFolder')}: ${preview.folder}`] : []),
    ...preview.changes.map((c) => `${t('bot.report.rerunChanged')}: ${c}`),
    ...preview.blocked.map((b) => `${t('bot.report.rerunBlocked')}: ${b}`),
    ...(preview.same && preview.blocked.length === 0 ? [t('bot.report.rerunUnchanged')] : []),
  ];
  const description = lines.join('\n');
  if (preview.blocked.length > 0) return { title, description };
  return { title, description, confirmLabel: t(preview.same ? 'bot.report.rerunSame' : 'bot.report.rerunNow') };
}
