// MC-577: 봇 현황's model (bot_board.rs `botBoard`) and its words, apart from its drawing (BotBoard.tsx): what a job waits for, what
// it lets through, what is then done and what follows, how it stands now, and where today's runs sit on the day's line.
import type { Translate } from '../i18n/locale';
import type { RunState } from './botHomeRules';
import { runDots } from './botHomeRules';
import { naturalWhen, nextRunWords, scheduleWords } from './botTime';
import { actionWords, conditionsWords, eventWatch, githubEvents, githubWatch, ruleOf, type HostCondition, type RulePolicy, type RuleWith, type Watch } from './botWizardRules';
import type { ReportStatus } from './reportRules';

export type BoardKind = 'schedule' | 'github' | 'linear' | 'webhook' | 'standing' | 'event' | 'bot' | 'mcp' | 'folder' | 'web';
/** The kinds as a person tells them apart: by what has to happen first. */
export type BoardGroup = 'time' | 'notice' | 'watch' | 'folder' | 'chain';

export interface BoardRun {
  id: string;
  state: RunState;
  at: string;
  why?: string | null;
  report?: { id: string; status: ReportStatus; summary: string } | null;
}
export type BoardTarget =
  /** `pane` null: there is no bot of that name. */
  | { kind: 'bot'; handle: string; pane: string | null }
  | { kind: 'pane'; title?: string | null }
  | { kind: 'new'; agent: string; worktree?: boolean };

/** What a trigger listens to, as the host keeps it (`type` its kind). */
export interface BoardSource {
  type: string;
  events?: string[];
  repo?: string | null;
  states?: string[];
  preset?: string | null;
  name?: string;
  bot?: string;
  on?: string[];
  server?: string;
  tool?: string;
  path?: string | null;
  patterns?: string[];
  url?: string;
  keywords?: string[];
  everyMinutes?: number;
}

export interface BoardJob {
  key: string;
  name: string;
  kind: BoardKind;
  workspace: string;
  enabled: boolean;
  /** The app's own; false for one written in a `.mighty.yaml`, which is changed there. */
  own: boolean;
  runnable: boolean;
  /** Why it does not run now, in the host's words. */
  why?: string | null;
  next?: string | null;
  target: BoardTarget;
  do: 'ask' | 'develop' | 'run' | 'emit';
  with?: RuleWith | null;
  steps?: string[];
  prompt: string;
  /** Its newest runs, the newest first. */
  runs: BoardRun[];
  when?: { at: string; catchUp: 'once' | 'skip'; precheck?: string | null };
  on?: BoardSource;
  where?: HostCondition[];
  policy?: RulePolicy | null;
  approves?: boolean;
}
export interface BoardBot { pane: string; handle: string; asleep: boolean; muted: boolean; spent?: number | null; budget?: number | null }
export interface BoardApproval { id: string; key: string; name: string; what: string; title?: string | null; at: string }
export interface BoardModel {
  paused: boolean;
  wake: { supported: boolean; on: boolean };
  /** The webhook listener takes calls now. */
  listening: boolean;
  bots: BoardBot[];
  jobs: BoardJob[];
  approvals: BoardApproval[];
  today: (BoardRun & { job: string })[];
}

export function isBoard(value: unknown): value is BoardModel {
  const v = value as Partial<BoardModel> | null;
  return typeof v === 'object' && v !== null && Array.isArray(v.jobs) && Array.isArray(v.bots) && Array.isArray(v.today) && Array.isArray(v.approvals);
}

// ── The kinds ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

export const groupOrder: readonly BoardGroup[] = ['time', 'notice', 'watch', 'folder', 'chain'];
const groupOfKind: Record<BoardKind, BoardGroup> = {
  schedule: 'time', github: 'notice', linear: 'notice', webhook: 'notice', event: 'notice', web: 'watch', standing: 'watch', mcp: 'watch', folder: 'folder', bot: 'chain',
};
export const groupTitles: Record<BoardGroup, string> = {
  time: 'botBoard.kind.time', notice: 'botBoard.kind.notice', watch: 'botBoard.kind.watch', folder: 'botBoard.kind.folder', chain: 'botBoard.kind.chain',
};
export const groupOf = (job: Pick<BoardJob, 'kind'>): BoardGroup => groupOfKind[job.kind] ?? 'notice';

/** A kind's own name, as the settings call it. */
export function kindName(kind: BoardKind, t: Translate): string {
  switch (kind) {
    case 'schedule': return t('automation.kind.schedule');
    case 'github': return 'GitHub';
    case 'linear': return 'Linear';
    case 'webhook': return t('automation.kind.webhook');
    case 'standing': return t('automation.kind.standing');
    case 'event': return t('automation.kind.event');
    case 'bot': return t('automation.kind.bot');
    case 'mcp': return t('automation.kind.mcp');
    case 'folder': return t('automation.kind.folder');
    case 'web': return t('automation.kind.web');
  }
}

/** The kinds offered at the board's foot while no job is of them (Linear needs its key first, so the settings offer it). */
const offered: readonly BoardKind[] = ['schedule', 'github', 'webhook', 'web', 'standing', 'mcp', 'folder', 'bot', 'event'];
export function unusedKinds(jobs: readonly BoardJob[]): BoardKind[] {
  return offered.filter((kind) => !jobs.some((job) => job.kind === kind));
}

export interface BoardSection { key: string; title: string; note: string; jobs: BoardJob[]; group?: BoardGroup; gone?: boolean; pane?: string }

const counted = (jobs: readonly BoardJob[], t: Translate) => {
  const off = jobs.filter((job) => !job.enabled).length;
  return off > 0 ? t('botBoard.itemsOff', { count: jobs.length, off }) : t('botBoard.items', { count: jobs.length });
};

/** The jobs by what starts them (each group in the host's order, the soonest first), the empty groups left out. */
export function byKind(board: BoardModel, t: Translate): BoardSection[] {
  return groupOrder.flatMap((group) => {
    const jobs = board.jobs.filter((job) => groupOf(job) === group);
    if (jobs.length === 0) return [];
    const kinds = [...new Set(jobs.map((job) => job.kind))].map((kind) => kindName(kind, t));
    return [{ key: group, group, title: t(groupTitles[group]), note: [...kinds, counted(jobs, t)].join(' · '), jobs }];
  });
}

/** The jobs by who works, in the order the first job of each comes. */
export function byBot(board: BoardModel, t: Translate): BoardSection[] {
  const sections = new Map<string, BoardSection>();
  for (const job of board.jobs) {
    const title = whoWords(job.target, t);
    const key = job.target.kind + ':' + title;
    const at = sections.get(key);
    if (at) at.jobs.push(job);
    else sections.set(key, { key, title, note: '', jobs: [job], gone: missing(job), pane: job.target.kind === 'bot' ? job.target.pane ?? undefined : undefined });
  }
  return [...sections.values()].map((section) => {
    const bot = board.bots.find((b) => b.pane === section.pane);
    const spent = bot ? spentToday(bot, t) : '';
    return { ...section, note: [counted(section.jobs, t), section.gone ? t('botBoard.gone.short') : '', bot?.asleep ? t('bot.sidebar.asleep') : '', spent].filter(Boolean).join(' · ') };
  });
}

/** The bots no job is sent to: a loop's own apart from the ones a person calls. */
export function calledBots(board: BoardModel, loopBots: ReadonlySet<string>): { called: BoardBot[]; loops: BoardBot[] } {
  const busy = new Set(board.jobs.flatMap((job) => (job.target.kind === 'bot' && job.target.pane ? [job.target.pane] : [])));
  const free = board.bots.filter((bot) => !busy.has(bot.pane));
  return { called: free.filter((bot) => !loopBots.has(bot.pane)), loops: free.filter((bot) => loopBots.has(bot.pane)) };
}

/** The bots a job may be given to, the ones with jobs first (a loop's own is its loop's). */
export function botsToAsk(board: BoardModel, loopBots: ReadonlySet<string>): BoardBot[] {
  const { called } = calledBots(board, loopBots);
  const free = new Set(called.map((bot) => bot.pane));
  return [...board.bots.filter((bot) => !free.has(bot.pane) && !loopBots.has(bot.pane)), ...called];
}

// ── A job in words: 조건 → 거르기 → 하는 일 → 끝나면 ───────────────────────────────────────────────────────────────────────────

const lastPart = (path: string) => path.split(/[/\\]/).filter(Boolean).pop() ?? path;

/** A page's address without what every address has. */
const placeOf = (url: string) => {
  try {
    const { host, pathname } = new URL(url);
    return host.replace(/^www\./, '') + (pathname === '/' ? '' : pathname.replace(/\/$/, ''));
  } catch {
    return url;
  }
};

const githubKeys = new Map<string, string>(githubEvents.map((event) => [event.value, event.key]));

/** What has to happen, as a sentence's first half (매일 오전 7:00, 릴리스가 끝나면). */
export function whenTitle(job: Pick<BoardJob, 'when' | 'on'>, t: Translate): string {
  if (job.when) return scheduleWords(job.when.at, t);
  const on = job.on;
  switch (on?.type) {
    case 'github': return (on.events ?? []).map((event) => { const key = githubKeys.get(event); return key ? t(key) : event; }).join(' · ') || 'GitHub';
    case 'linear': return on.states?.length ? t('botBoard.when.linear', { states: on.states.join(', ') }) : t('botBoard.when.linearAny');
    case 'webhook': return on.preset === 'github' ? t('botBoard.when.webhookFrom', { name: 'GitHub' })
      : on.preset === 'mightywork' ? t('botBoard.when.webhookFrom', { name: 'MightyWork' }) : t('botBoard.when.webhook');
    case 'standing': return t('botBoard.when.standing');
    case 'event': return on.name === 'release.done' ? t('botBoard.when.releaseDone')
      : on.name === 'loop.passed' ? t('botBoard.when.loopPassed')
      : on.name === 'loop.merged' ? t('botBoard.when.loopMerged') : t('bot.wizard.event.when', { name: on.name ?? '' });
    case 'bot': {
      const failed = on.on?.length === 1 && on.on[0] === 'failed';
      const bot = (on.bot ?? '*').replace(/^@/, '');
      return bot === '*' ? t(failed ? 'bot.wizard.bot.anyFailed' : 'bot.wizard.bot.any') : t(failed ? 'bot.wizard.bot.whenFailed' : 'bot.wizard.bot.when', { bot });
    }
    case 'mcp': return on.preset === 'mightywork' ? t('bot.wizard.watch.mightywork') : t('botBoard.when.mcp', { server: on.server ?? '', tool: on.tool ?? '' });
    case 'folder': return t('bot.wizard.folder.when', { folder: on.path ? lastPart(on.path) : 'inbox/' });
    case 'web': return on.url ? t('bot.wizard.web.when', { url: placeOf(on.url) }) : t('bot.wizard.web.whenEmpty');
    default: return on?.type ?? '';
  }
}

/** How often a watch looks. */
export function checksWords(everyMinutes: number | undefined, t: Translate): string {
  if (!everyMinutes) return '';
  if (everyMinutes === 60) return t('botBoard.checks.hourly');
  return everyMinutes % 60 === 0 ? t('botBoard.checks.hours', { hours: everyMinutes / 60 }) : t('botBoard.checks.minutes', { minutes: everyMinutes });
}

/** The quieter line under it: the job's name, and where or how often it looks. */
export function whenDetail(job: Pick<BoardJob, 'name' | 'on'>, t: Translate): string {
  const on = job.on;
  const spoken = on?.type === 'event' && ['release.done', 'loop.passed', 'loop.merged'].includes(on.name ?? '') ? on.name : '';
  return [job.name, on?.repo ?? '', on?.type === 'folder' ? on.path ?? '' : '', spoken, checksWords(on?.everyMinutes, t)].filter(Boolean).join(' · ');
}

/** The words its conditions are said by. */
function watchOf(on: BoardSource | undefined): Watch {
  switch (on?.type) {
    case 'github': {
      const event = on.events?.[0];
      return githubEvents.some((e) => e.value === event) ? githubWatch(event as (typeof githubEvents)[number]['value']) : 'other';
    }
    case 'webhook': return on.preset === 'github' ? 'pr' : on.preset === 'mightywork' ? 'mightywork' : 'other';
    case 'mcp': return on.preset === 'mightywork' ? 'mightywork' : 'other';
    case 'event': return eventWatch(on.name ?? '');
    case 'standing': return 'standing';
    case 'bot': return 'bot';
    case 'folder': return 'folder';
    case 'web': return 'web';
    default: return 'other';
  }
}

/** What it lets through and how it holds back, a line each (none: nothing is held back). */
export function filterWords(job: Pick<BoardJob, 'when' | 'on' | 'where' | 'policy' | 'approves'>, wake: BoardModel['wake'], t: Translate): string[] {
  if (job.when) {
    return [
      job.when.precheck ? t('botBoard.filter.precheck') : '',
      wake.on ? t('botBoard.filter.wake') : t(job.when.catchUp === 'skip' ? 'botBoard.filter.skip' : 'botBoard.filter.once'),
    ].filter(Boolean);
  }
  const p = job.policy ?? {};
  return [
    ...conditionsWords(watchOf(job.on), ruleOf({ where: job.where ?? [] }).conditions, t),
    job.on?.patterns?.length ? t('botBoard.filter.files', { patterns: job.on.patterns.join(', ') }) : '',
    job.on?.keywords?.length ? t('botBoard.filter.words', { words: job.on.keywords.join(', ') }) : '',
    p.oncePer === 'subject' ? t('bot.wizard.limits.oncePer') : '',
    p.dailyCap ? t('botBoard.filter.cap', { count: p.dailyCap }) : '',
    p.cooldownMinutes ? t('botBoard.filter.cooldown', { minutes: p.cooldownMinutes }) : '',
    p.concurrency ? t('botBoard.filter.concurrency', { count: p.concurrency }) : '',
    p.maxRuns ? t('botBoard.filter.runs', { count: p.maxRuns }) : '',
    p.until ? t('botBoard.filter.until', { until: p.until }) : '',
    job.approves ? t('bot.wizard.say.approve') : '',
  ].filter(Boolean);
}

/** A line without its Markdown marks: the heading's, the bold's (a path's ** stays) and the code's. */
const bare = (line: string): string => line.replace(/^\s*#{1,6}\s+/, '').replace(/(?<![/\w])\*\*(\S(?:.*?\S)?)\*\*(?!\/)/g, '$1').replace(/\x60/g, '');

/** A request as written, for reading: its lines and lists stay, its marks do not. */
export const promptWords = (prompt: string): string => prompt.split('\n').map(bare).join('\n').replace(/\n{3,}/g, '\n\n').trim();

/** A request's first sentence without its Markdown marks (the next one too when it is only a few letters), a heading only when there is
 * nothing under it. */
export function gist(prompt: string): string {
  const lines = prompt.split('\n').filter((line) => line.trim());
  const body = lines.filter((line) => !/^\s*#{1,6}\s/.test(line));
  const sentences = (body.length > 0 ? body : lines)
    .map((line) => bare(line.replace(/^\s*(?:[-*+]\s+|\d+[.)]\s+|>\s*)/, '')).trim())
    .flatMap((line) => line.replace(/([.!?。！？])\s+/g, '$1\n').split('\n'))
    .filter(Boolean);
  let said = '';
  for (const sentence of sentences) {
    said = said ? `${said} ${sentence}` : sentence;
    if ([...said].length >= 12) break;
  }
  return said.replace(/[.。:：]$/, '');
}

/** What is done, in the row: a command or an event as it is, else what the request asks for. */
export function doWords(job: Pick<BoardJob, 'do' | 'with' | 'prompt' | 'steps'>, t: Translate): string {
  if (job.do === 'run' || job.do === 'emit') return actionWords(ruleOf({ do: job.do, with: job.with ?? {} }), t);
  return gist(job.prompt) || (job.steps?.length ? t('botBoard.do.steps', { count: job.steps.length }) : actionWords(ruleOf({ do: job.do, with: job.with ?? {} }), t));
}

/** The line beside it: it develops, goes step by step, or waits for a yes first. */
export function doNote(job: Pick<BoardJob, 'do' | 'with' | 'steps' | 'approves'>, t: Translate): string {
  return [
    job.approves ? t('bot.wizard.say.approve') : '',
    job.do === 'develop' ? actionWords(ruleOf({ do: 'develop', with: job.with ?? {} }), t) : '',
    job.steps?.length ? t('botBoard.do.steps', { count: job.steps.length }) : '',
  ].filter(Boolean).join(' · ');
}

export function whoWords(target: BoardTarget, t: Translate): string {
  switch (target.kind) {
    case 'bot': return '@' + target.handle;
    case 'pane': return t('botBoard.who.pane', { title: target.title ?? '' });
    case 'new': return t(target.worktree ? 'botBoard.who.worktree' : 'botBoard.who.new', { agent: target.agent });
  }
}

/** Sent to a bot that is not there. */
export const missing = (job: Pick<BoardJob, 'target'>): boolean => job.target.kind === 'bot' && job.target.pane === null;

const eventTakes = (name: string, sent: string) => name === sent || (name.endsWith('*') && sent.startsWith(name.slice(0, -1)));

/** What two bots' names are compared by, as the host does (PaneBot::key). */
const handleKey = (handle: string) => handle.trim().replace(/^@+/, '').normalize('NFC').toLowerCase();

/** The jobs its end starts, as the host wakes them (chain.rs `wakes`): the ones waiting for this bot, unless they are its own, and the
 * ones waiting for the event it sends. */
export function followers(job: BoardJob, jobs: readonly BoardJob[]): BoardJob[] {
  const source = job.target.kind === 'bot' ? handleKey(job.target.handle) : null;
  const sent = job.do === 'emit' ? job.with?.event?.trim() : undefined;
  return jobs.filter((other) => {
    if (other.key === job.key || !other.enabled) return false;
    if (other.on?.type === 'bot' && source !== null && job.do !== 'emit') {
      const bot = handleKey(other.on.bot ?? '*');
      return (bot === '*' || bot === source) && !(other.target.kind === 'bot' && handleKey(other.target.handle) === source);
    }
    return other.on?.type === 'event' && sent !== undefined && eventTakes(other.on.name ?? '', sent);
  });
}

/** What happens when it is done, a line each. */
export function afterWords(job: BoardJob, board: BoardModel, t: Translate): string[] {
  if (missing(job)) return [t('botBoard.after.gone')];
  const target = job.target;
  const bot = target.kind === 'bot' ? board.bots.find((b) => b.pane === target.pane) : undefined;
  const last = job.runs.find((run) => run.report?.summary)?.report;
  return [
    bot && job.do !== 'run' && job.do !== 'emit' ? t(bot.muted ? 'botBoard.after.muted' : 'botBoard.after.report') : t('botBoard.after.record'),
    ...followers(job, board.jobs).map((next) => t('botBoard.after.then', { who: whoWords(next.target, t), name: next.name })),
    last ? t('botBoard.after.last', { summary: last.summary }) : '',
  ].filter(Boolean);
}

// ── How it stands ─────────────────────────────────────────────────────────────────────────────────────────────────────────

/** A past time as a person says it: today's and yesterday's by name, an older one by its date. */
export function pastWords(at: string, t: Translate, now: Date): string {
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return '';
  const time = `${String(when.getHours()).padStart(2, '0')}:${String(when.getMinutes()).padStart(2, '0')}`;
  const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) / 86_400_000;
  const ago = day(now) - day(when);
  if (ago === 0) return t('bot.time.today', { time });
  if (ago === 1) return t('botHome.check.yesterday', { time });
  return nextRunWords(at, now) ?? '';
}

export interface Told { dot: string; words: string }

/** How a run went: what its bot reported when it did, else how it ended. */
export function runTold(run: BoardRun, t: Translate): Told {
  if (run.state === 'done') {
    switch (run.report?.status) {
      case 'report': return { dot: 'dot-run', words: t('botBoard.result.report') };
      case 'ok': return { dot: 'dot-done', words: t('botHome.check.kind.nothingNew') };
      case 'needs': return { dot: 'dot-wait', words: t('botBoard.result.needs') };
      case 'failed': return { dot: 'dot-err', words: t('automation.state.failed') };
      default: return { dot: 'dot-done', words: t('automation.state.done') };
    }
  }
  const words: Record<Exclude<RunState, 'done'>, string> = {
    running: t('automation.state.running'), blocked: t('automation.state.blocked'), failed: t('automation.state.failed'),
    stopped: t('automation.state.stopped'), skipped: t('automation.state.skipped'),
  };
  return { dot: runDots[run.state], words: words[run.state] };
}

export interface Standing extends Told { running?: boolean; bad?: boolean; sub: string }

/** The row's last column: what holds it now, most pressing first, else how its last run went, and what comes next. */
export function standing(job: BoardJob, board: BoardModel, t: Translate, now: Date): Standing {
  const last = job.runs[0];
  const next = naturalWhen(job.next, t, now);
  const coming = next ? t('automation.jobs.next', { at: next }) : '';
  if (last?.state === 'running' || last?.state === 'blocked') return { ...runTold(last, t), running: last.state === 'running', sub: pastWords(last.at, t, now) };
  const approval = board.approvals.find((a) => a.key === job.key);
  if (approval) return { dot: 'dot-wait', words: t('botBoard.result.approval'), sub: pastWords(approval.at, t, now) };
  if (!job.enabled) return { dot: 'dot-off', words: t('automation.jobs.off'), sub: '' };
  if (missing(job)) return { dot: 'dot-err', bad: true, words: t('botBoard.result.gone'), sub: job.own ? t('botBoard.result.goneFix') : '' };
  if (job.why) return { dot: 'dot-wait', words: job.why, sub: coming };
  if (job.on?.type === 'webhook' && !board.listening) return { dot: 'dot-wait', words: t('botBoard.result.notListening'), sub: t('botBoard.result.notListeningFix', { switch: t('automation.listener.title') }) };
  const target = job.target;
  if (target.kind === 'bot' && board.bots.some((b) => b.pane === target.pane && b.asleep)) return { dot: 'dot-off', words: t('bot.sidebar.asleep'), sub: '' };
  const sub = coming || (job.on ? t('botHome.listening') : '');
  if (!last) return { dot: 'dot-idle', words: t('botBoard.result.never'), sub };
  const told = runTold(last, t);
  return { dot: told.dot, words: [told.words, pastWords(last.at, t, now)].filter(Boolean).join(' · '), sub };
}

/** Its last runs in one line: how many, and how many of each end (최근 14번: 완료 13 · 건너뜀 1). */
export function historyWords(runs: readonly BoardRun[], t: Translate): string {
  if (runs.length === 0) return t('botBoard.result.never');
  const states: readonly [RunState, string][] = [
    ['running', t('automation.state.running')], ['blocked', t('automation.state.blocked')], ['done', t('automation.state.done')],
    ['failed', t('automation.state.failed')], ['stopped', t('automation.state.stopped')], ['skipped', t('automation.state.skipped')],
  ];
  const parts = states.flatMap(([state, word]) => { const n = runs.filter((run) => run.state === state).length; return n > 0 ? [`${word} ${n}`] : []; });
  return `${t('botBoard.history', { count: runs.length })}: ${parts.join(' · ')}`;
}

/** What a bot spent today of its budget (nothing said of a bot that spent nothing and has none). */
export function spentToday(bot: Pick<BoardBot, 'spent' | 'budget'>, t: Translate): string {
  const spent = '$' + (bot.spent ?? 0).toFixed(2);
  if (typeof bot.budget === 'number') return t('botHome.spentOf', { spent, budget: '$' + bot.budget.toFixed(2) });
  return bot.spent ? t('botHome.spent', { spent }) : '';
}
export const pastBudget = (bot: Pick<BoardBot, 'spent' | 'budget'>): boolean => typeof bot.budget === 'number' && (bot.spent ?? 0) >= bot.budget;

/** The page's line under its title. */
export function headWords(board: BoardModel, t: Translate, now: Date): string {
  const next = board.jobs.map((job) => job.next).filter((at): at is string => Boolean(at)).sort((a, b) => Date.parse(a) - Date.parse(b))[0];
  const at = naturalWhen(next, t, now);
  return [
    t('botBoard.count.bots', { count: board.bots.length }),
    t('botBoard.count.on', { count: board.jobs.filter((job) => job.enabled).length }),
    t('botBoard.count.runs', { count: board.today.length }),
    at ? t('automation.jobs.next', { at }) : '',
  ].filter(Boolean).join(' · ');
}

// ── Today's line ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/** A dot on the day's line: where (percent of the day), how many places it stands aside for the ones of the same time. */
export interface StripPoint extends Told { id: string; job: string; at: number; shift: number; title: string; next: boolean }

/** The part of the calendar day gone at `when`, in percent. */
export const dayPart = (when: Date): number => ((when.getHours() * 60 + when.getMinutes()) / 1440) * 100;

const slotMinutes = 20;
/** The dots one slot of the day draws; the rest are counted in the last one's words. */
const slotDots = 3;

/** Today's runs and the fires still to come today, each at its time. */
export function stripPoints(board: BoardModel, t: Translate, now: Date): StripPoint[] {
  const names = new Map(board.jobs.map((job) => [job.key, `${whoWords(job.target, t)} ${job.name}`]));
  const all = board.today.flatMap((run) => {
    const at = new Date(run.at);
    return Number.isNaN(at.getTime()) ? [] : [{ id: run.id, job: run.job, when: at, next: false, ...runTold(run, t) }];
  });
  for (const job of board.jobs) {
    const at = job.next ? new Date(job.next) : null;
    if (at && at.getTime() > now.getTime() && at.toDateString() === now.toDateString()) {
      all.push({ id: 'next:' + job.key, job: job.key, when: at, next: true, dot: 'dot-next', words: t('botBoard.today.next') });
    }
  }
  all.sort((a, b) => a.when.getTime() - b.when.getTime());
  const slots = new Map<number, StripPoint[]>();
  const over = new Map<number, number>();
  for (const { when, ...point } of all) {
    const slot = Math.floor((when.getHours() * 60 + when.getMinutes()) / slotMinutes);
    const drawn = slots.get(slot) ?? [];
    if (drawn.length === slotDots) { over.set(slot, (over.get(slot) ?? 0) + 1); continue; }
    const time = `${String(when.getHours()).padStart(2, '0')}:${String(when.getMinutes()).padStart(2, '0')}`;
    drawn.push({ ...point, at: drawn[0]?.at ?? dayPart(when), shift: drawn.length, title: `${time} ${names.get(point.job) ?? ''}: ${point.words}` });
    slots.set(slot, drawn);
  }
  for (const [slot, count] of over) {
    const last = slots.get(slot)?.[slotDots - 1];
    if (last) last.title += ` ${t('botBoard.today.more', { count })}`;
  }
  return [...slots.values()].flat();
}

/** What the drawn dots mean, one of each. */
export function legend(points: readonly StripPoint[]): Told[] {
  const seen = new Map<string, Told>();
  for (const { dot, words } of points) if (!seen.has(dot + words)) seen.set(dot + words, { dot, words });
  return [...seen.values()];
}
