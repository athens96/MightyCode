// MC-144: the bot home's model (bot_home.rs `botHome`) and its rules, apart from its drawing (BotHome.tsx): what its head says, a
// job's one line, a run's one line.
import { nextRunWords } from './botTime';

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
  const at = nextRunWords(next?.next ?? undefined, now);
  if (next && at) return t('botHome.next', { at, name: next.name });
  return t(home.jobs.some((job) => job.runnable) ? 'botHome.listening' : 'botHome.nothing');
}

/** What it spent today, of its budget when it has one. */
export function spentWords(home: BotHomeModel, t: Translate): string {
  const spent = '$' + home.spent.toFixed(2);
  return typeof home.budget === 'number' ? t('botHome.spentOf', { spent, budget: '$' + home.budget.toFixed(2) }) : t('botHome.spent', { spent });
}

/** A job's line: why it does not run, else its next run, else what starts it. */
export function jobLine(job: BotHomeJob, t: Translate, now: Date = new Date()): string {
  const next = nextRunWords(job.next ?? undefined, now);
  const when = job.schedule ? job.what : `${job.kind} · ${job.what}`;
  return [job.why, !job.why && next ? t('bot.sidebar.nextRun', { at: next }) : '', when].filter(Boolean).join(' · ');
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
