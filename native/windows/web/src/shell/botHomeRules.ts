// MC-144: the bot home's model (bot_home.rs `botHome`) and its rules, apart from its drawing (BotHome.tsx): what its head says, a
// job's one line, a run's one line.
import { naturalWhen, nextRunWords, scheduleWords } from './botTime';

export interface BotHomeJob {
  key: string;
  name: string;
  kind: string;
  schedule: boolean;
  what: string;
  /** RFC 3339: its next run, when it runs on a schedule and nothing holds it. */
  next?: string | null;
  enabled: boolean;
  /** The app's own: turned here. A `.mighty.yaml` one is turned in its file. */
  own: boolean;
  runnable: boolean;
  /** Why it does not run. */
  why?: string | null;
  last?: { state: RunState; at: string } | null;
}

export type RunState = 'running' | 'blocked' | 'done' | 'failed' | 'stopped' | 'skipped';

export interface BotHomeRun {
  id: string;
  name: string;
  state: RunState;
  word: string;
  reason: string;
  why?: string | null;
  at: string;
  costUsd?: number | null;
  url?: string | null;
  pane?: string | null;
  /** How many alike skips in a row it stands for. */
  times: number;
  /** MC-187: what each step of its recipe came to. */
  steps?: StepRun[];
}

/** MC-187: one step's line of a run. */
export interface StepRun {
  id: string;
  kind: string;
  state: 'done' | 'failed' | 'skipped';
  ms: number;
  exit?: number;
  route?: string;
  note?: string;
}

/** MC-183: a bot's runs over the last `days` days (bot_home.rs `metrics`). */
export interface BotMetrics {
  days: number;
  runs: number;
  done: number;
  failed: number;
  successPercent?: number | null;
  quiet: number;
  interventions: number;
  averageCost?: number | null;
  spent: number;
}

/** MC-188: what a bot just made says before it has run once. */
export interface BotOnboarding {
  greeting: string;
  facts: string[];
  jobs: { key: string; name: string; what: string; schedule: boolean }[];
  ask: string;
}

export interface BotHomeApproval {
  id: string;
  name: string;
  what: string;
  subject: string;
  title: string;
  at: string;
}

export interface BotHomeModel {
  pane: string;
  handle: string;
  title: string;
  agent: string;
  workspace?: string | null;
  permission: string;
  /** Its runs ask for nothing (full access, or the agent decides). */
  wide: boolean;
  asleep: boolean;
  muted: boolean;
  paused: boolean;
  spent: number;
  budget?: number | null;
  approvals: BotHomeApproval[];
  jobs: BotHomeJob[];
  runs: BotHomeRun[];
  metrics?: BotMetrics[];
  onboarding?: BotOnboarding | null;
}

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

/** The dot of a run's state. */
export const runDots: Record<RunState, string> = {
  running: 'dot-run', blocked: 'dot-wait', done: 'dot-done', failed: 'dot-err', stopped: 'dot-idle', skipped: 'dot-idle',
};

/** A run's state in words (the host's own `automation.state.*`). */
const stateKeys: Record<RunState, string> = {
  running: 'automation.state.running',
  blocked: 'automation.state.blocked',
  done: 'automation.state.done',
  failed: 'automation.state.failed',
  stopped: 'automation.state.stopped',
  skipped: 'automation.state.skipped',
};

/** What a job's dot says: how its last run went and when. */
export function lastWords(last: { state: RunState; at: string }, t: Translate, now: Date = new Date()): string {
  return [t('botHome.lastRun', { state: t(stateKeys[last.state]) }), nextRunWords(last.at, now)].filter(Boolean).join(' · ');
}

/** What the bot is told by in its head: paused, asleep, its budget spent, else its next run, else that it waits for events or nothing. */
export function headLine(home: BotHomeModel, t: Translate, now: Date = new Date()): string {
  if (home.paused) return t('automation.paused.short');
  if (home.asleep) return t('bot.sidebar.asleep');
  if (typeof home.budget === 'number' && home.spent >= home.budget) return t('botHome.overBudget');
  const next = home.jobs.find((job) => job.next);
  const at = naturalWhen(next?.next, t, now);
  if (next && at) return t('botHome.next', { at, name: next.name });
  return t(home.jobs.some((job) => job.runnable) ? 'botHome.listening' : 'botHome.nothing');
}

/** What it spent today, of its budget when it has one. */
export function spentWords(home: BotHomeModel, t: Translate): string {
  const spent = '$' + home.spent.toFixed(2);
  return typeof home.budget === 'number' ? t('botHome.spentOf', { spent, budget: '$' + home.budget.toFixed(2) }) : t('botHome.spent', { spent });
}

/** A job's line: why it does not run, else its readable schedule and next run, else what starts it. */
export function jobLine(job: BotHomeJob, t: Translate, now: Date = new Date()): string {
  const next = naturalWhen(job.next, t, now);
  const when = job.schedule ? scheduleWords(job.what, t) : `${job.kind} · ${job.what}`;
  return [job.why, when, !job.why && next ? t('bot.sidebar.nextRun', { at: next }) : ''].filter(Boolean).join(' · ');
}

/** A run's line: when, how it went (how many times alike), what it cost, then why it was or what started it. */
export function runLine(run: BotHomeRun, now: Date = new Date()): string {
  const word = run.times > 1 ? `${run.word} ×${run.times}` : run.word;
  const cost = typeof run.costUsd === 'number' ? '$' + run.costUsd.toFixed(2) : '';
  return [nextRunWords(run.at, now), word, cost, run.why || run.reason].filter(Boolean).join(' · ');
}

/** Whether the model is one (the bot's pane may be gone). */
export function isHome(value: unknown): value is BotHomeModel {
  return typeof value === 'object' && value !== null && typeof (value as BotHomeModel).handle === 'string' && Array.isArray((value as BotHomeModel).jobs);
}

/** MC-183: a window's figures in one line: runs, success, quiet passes, interventions and the mean cost of a run. */
export function metricsLine(m: BotMetrics, t: Translate): string {
  if (m.runs === 0 && m.quiet === 0) return t('botHome.metrics.none');
  return [
    t('botHome.metrics.runs', { count: m.runs }),
    typeof m.successPercent === 'number' ? t('botHome.metrics.success', { percent: m.successPercent }) : '',
    t('botHome.metrics.quiet', { count: m.quiet }),
    t('botHome.metrics.interventions', { count: m.interventions }),
    typeof m.averageCost === 'number' ? t('botHome.metrics.average', { cost: '$' + m.averageCost.toFixed(2) }) : '',
  ].filter(Boolean).join(' · ');
}

/** MC-187: a run's steps in one line: `check ✓ 1.2 s · pick ✓ → fix · work ⏭`. */
export function stepsLine(steps: readonly StepRun[]): string {
  const mark = { done: '✓', failed: '✗', skipped: '⏭' } as const;
  return steps
    .map((s) => {
      const took = s.ms >= 100 ? ` ${(s.ms / 1000).toFixed(1)} s` : '';
      const exit = typeof s.exit === 'number' && s.exit !== 0 ? ` exit ${s.exit}` : '';
      return `${s.id} ${mark[s.state]}${s.route ? ` → ${s.route}` : ''}${exit}${s.state === 'skipped' ? '' : took}`;
    })
    .join(' · ');
}
