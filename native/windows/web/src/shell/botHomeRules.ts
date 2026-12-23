// MC-144: the bot home's model (bot_home.rs `botHome`) and its rules, apart from its drawing (BotHome.tsx): what its head says, a
// job's one line, a run's one line.
import type { OnceWaitingCard } from './onceRequestRules';
import type { JobChecks } from './botChecks';
import { botNow, naturalWhen, nextRunWords, scheduleWords } from './botTime';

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
  /** MC-179: whether this job can run a read-only Dry Run preview. */
  canDryRun?: boolean;
  /** Why it does not run. */
  why?: string | null;
  last?: { state: RunState; at: string } | null;
  /** MC-440: the coming fire the person skipped with 이번만 건너뛰기 (RFC 3339). */
  skipped?: string | null;
  /** MC-445: its looks: the last that went through, the times it could not look, its check history (view only). */
  checks?: JobChecks | null;
}

export type RunState = 'running' | 'blocked' | 'done' | 'failed' | 'stopped' | 'skipped';

/** MC-179: one file change recorded by a non-Git folder snapshot. */
export interface SnapshotFileChange {
  status: 'A' | 'M' | 'D' | 'R' | string;
  path: string;
  oldPath?: string | null;
}

/** MC-179: why a non-Git folder snapshot was skipped instead of capturing a partial copy. */
export type SnapshotSkipReason =
  | { kind: 'tooManyFiles'; count: number; limit: number }
  | { kind: 'tooLarge'; bytes: number; limit: number }
  | { kind: 'storeFull'; used: number; limit: number };

/** MC-179: non-Git folder snapshot summary attached to a bot run or report card. */
export interface FolderSnapshotSummary {
  id: string;
  changes: SnapshotFileChange[];
  more?: number;
  skipped?: SnapshotSkipReason | null;
  skippedWords?: string | null;
  revertedAt?: string | null;
  /** MC-323: paths the snapshot could not see (unreadable, a symlink, ...); a revert does not restore them. */
  notCovered?: string[];
  notCoveredMore?: number;
}

/** MC-179: one expected file change reported by a Dry Run preview. */
export interface DryRunExpectedChange {
  action: 'create' | 'modify' | 'move' | 'delete' | string;
  path: string;
  fromPath?: string | null;
  detail: string;
}

/** MC-179: structured result of a read-only Dry Run preview. */
export interface DryRunResult {
  ok?: boolean;
  cancelled?: boolean;
  error?: string;
  jobKey?: string;
  jobName?: string;
  jobEnabled?: boolean;
  jobOwn?: boolean;
  schedule?: boolean;
  summary: string;
  plan: string[];
  expectedChanges: DryRunExpectedChange[];
  rawPlan?: string;
  model?: string | null;
  costUsd?: number | null;
  writeBlocked?: boolean;
  sandboxed?: boolean;
  reverted?: boolean;
  blockedPaths?: string[];
  pickedFolder?: string | null;
}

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
  /** MC-179: non-Git folder snapshot changes & revert metadata. */
  snapshot?: FolderSnapshotSummary | null;
  /** MC-442: its request waits for its turn in the pane's queue. */
  queued?: boolean;
  /** MC-442: the key of the job it is a run of (a schedule and a trigger of the same name are two); without it no job is its own. */
  job?: string | null;
  /** MC-442: a skip the person chose (이번만 건너뛰기, 모두 멈춤, the bot asleep, a catch-up already had), not a run that could not start. */
  chosen?: boolean;
  /** MC-492: it could not start because the day's budget was crossed (a record from before the budget only warned). */
  budget?: boolean;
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
  /** What would be written, and the event's page: the web client's, which has no approvals tab beside it (MC-522). */
  preview?: string | null;
  url?: string | null;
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
  /** None when the page may not know it (the web client, MC-522). */
  spent?: number | null;
  budget?: number | null;
  approvals: BotHomeApproval[];
  jobs: BotHomeJob[];
  /** Its last runs; none at all when the app is too old to tell the web client (MC-522). */
  runs?: BotHomeRun[];
  metrics?: BotMetrics[];
  onboarding?: BotOnboarding | null;
  /** MC-447: its one-time requests (bot_once.rs), newest first. */
  once?: OnceWaitingCard[];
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
export function lastWords(last: { state: RunState; at: string }, t: Translate, now: Date = botNow()): string {
  return [t('botHome.lastRun', { state: t(stateKeys[last.state]) }), nextRunWords(last.at, now)].filter(Boolean).join(' · ');
}

/** What the bot is told by in its head: paused, asleep, its budget spent, else its next run, else that it waits for events or nothing. */
export function headLine(home: BotHomeModel, t: Translate, now: Date = botNow()): string {
  if (home.paused) return t('automation.paused.short');
  if (home.asleep) return t('bot.sidebar.asleep');
  if (overBudget(home)) return t('botHome.overBudget');
  const next = home.jobs.find((job) => job.next);
  const at = naturalWhen(next?.next, t, now);
  if (next && at) return t('botHome.next', { at, name: next.name });
  return t(home.jobs.some((job) => job.runnable) ? 'botHome.listening' : 'botHome.nothing');
}

/** MC-492: it spent today's budget or more (the budget only warns: it keeps working). */
export function overBudget(home: Pick<BotHomeModel, 'spent' | 'budget'>): boolean {
  return typeof home.budget === 'number' && (home.spent ?? 0) >= home.budget;
}

/** What it spent today, of its budget when it has one. */
export function spentWords(home: BotHomeModel, t: Translate): string {
  if (typeof home.spent !== 'number') return '';
  const spent = '$' + home.spent.toFixed(2);
  return typeof home.budget === 'number' ? t('botHome.spentOf', { spent, budget: '$' + home.budget.toFixed(2) }) : t('botHome.spent', { spent });
}

/** A job's line: why it does not run, else its readable schedule and next run, else what starts it. */
export function jobLine(job: BotHomeJob, t: Translate, now: Date = botNow()): string {
  const next = naturalWhen(job.next, t, now);
  const when = job.schedule ? scheduleWords(job.what, t) : `${job.kind} · ${job.what}`;
  return [job.why, when, !job.why && next ? t('bot.sidebar.nextRun', { at: next }) : ''].filter(Boolean).join(' · ');
}

/** A run's line: when, how it went (how many times alike), what it cost, then why it was or what started it. */
export function runLine(run: BotHomeRun, now: Date = botNow()): string {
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

/** MC-179: locale key for a snapshot change status (`A` / `M` / `R` / `D`). */
export function snapshotStatusKey(status: string): string {
  switch (status.toUpperCase()) {
    case 'A': case 'CREATE': return 'bot.snapshot.status.A';
    case 'R': case 'MOVE': return 'bot.snapshot.status.R';
    case 'D': case 'DELETE': return 'bot.snapshot.status.D';
    default: return 'bot.snapshot.status.M';
  }
}

/** MC-179: CSS tone class for a snapshot/dry-run change status chip. */
export function snapshotStatusTone(status: string): 'add' | 'mod' | 'move' | 'del' {
  switch (status.toUpperCase()) {
    case 'A': case 'CREATE': return 'add';
    case 'R': case 'MOVE': return 'move';
    case 'D': case 'DELETE': return 'del';
    default: return 'mod';
  }
}

/** MC-179: human-readable explanation when a folder snapshot was skipped. */
export function snapshotSkipText(snapshot: FolderSnapshotSummary, t: Translate): string | null {
  if (snapshot.skippedWords) return snapshot.skippedWords;
  const reason = snapshot.skipped;
  if (!reason) return null;
  if (reason.kind === 'tooManyFiles') {
    return t('bot.snapshot.skippedFiles', { count: reason.count, limit: reason.limit });
  }
  const mb = (n: number) => `${Math.max(1, Math.round(n / (1024 * 1024)))}MB`;
  if (reason.kind === 'storeFull') {
    return t('bot.snapshot.skippedStoreFull', { size: mb(reason.used), limit: mb(reason.limit) });
  }
  return t('bot.snapshot.skippedSize', { size: mb(reason.bytes), limit: mb(reason.limit) });
}

/** MC-442: where a run stands, as the person reads it: taken (no pane yet), waiting its turn, going on, waiting for the person, done,
 *  could not start, failed on the way, stopped, or skipped as the person chose. */
export type RunPhase = 'accepted' | 'waitingTurn' | 'running' | 'needsYou' | 'done' | 'startFailed' | 'failed' | 'stopped' | 'skipped';

export const phaseKeys: Record<RunPhase, string> = {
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

export function runPhase(run: Pick<BotHomeRun, 'state' | 'pane' | 'queued' | 'chosen'>): RunPhase {
  switch (run.state) {
    case 'running': return run.queued ? 'waitingTurn' : run.pane ? 'running' : 'accepted';
    case 'blocked': return 'needsYou';
    case 'done': return 'done';
    case 'skipped': return run.chosen ? 'skipped' : 'startFailed';
    case 'failed': return run.pane ? 'failed' : 'startFailed';
    case 'stopped': return 'stopped';
  }
}

/** MC-442: the one thing a "now" card asks of the person: answer in its pane, open its pane to see what went wrong, run its job again;
 *  none while it only needs waiting for. */
export type NowAction = 'answer' | 'open' | 'runAgain' | null;

export interface NowCard {
  run: BotHomeRun;
  phase: RunPhase;
  action: NowAction;
  /** The job a 다시 실행 runs (only when its name names one job alone). */
  jobKey?: string;
  /** MC-440: it waits for its turn in the queue, so 이 요청 취소 can take it out alone. */
  cancellable: boolean;
  /** MC-492: it could not start past the day's budget, so 사용 내역 보기 shows what was spent. */
  usage: boolean;
}

/** MC-442: what stands now, for the head of the bot home: what waits for the person first, then what goes on, then each job's newest
 *  run when it could not start or failed (a later run of the same job that went well clears it). Waiting alone asks nothing. */
export function nowCards(home: Pick<BotHomeModel, 'runs' | 'jobs'>): NowCard[] {
  const order: Record<RunPhase, number> = { needsYou: 0, startFailed: 1, failed: 2, accepted: 3, waitingTurn: 4, running: 5, done: 9, stopped: 9, skipped: 9 };
  const newestOfJob = new Map<string, BotHomeRun>();
  // Runs are told apart by their job's key (a schedule and a trigger of the same name are two jobs). A run the host names no job of
  // stands alone: it is never matched to a job by its name, which another bot's job may share.
  const jobOf = (run: BotHomeRun) => run.job ?? `run:${run.id}`;
  // A skip the person chose is no card and offers no 다시 실행; nor does it clear an earlier failure, as it did not run.
  const runs = home.runs ?? [];
  for (const run of [...runs].filter((r) => runPhase(r) !== 'skipped').sort((a, b) => b.at.localeCompare(a.at))) {
    if (!newestOfJob.has(jobOf(run))) newestOfJob.set(jobOf(run), run);
  }
  const cards: NowCard[] = [];
  for (const run of runs) {
    const phase = runPhase(run);
    const live = phase === 'needsYou' || phase === 'accepted' || phase === 'waitingTurn' || phase === 'running';
    const broke = (phase === 'startFailed' || phase === 'failed') && newestOfJob.get(jobOf(run)) === run;
    if (!live && !broke) continue;
    const jobs = run.job ? home.jobs.filter((j) => j.key === run.job) : [];
    const job = jobs.length === 1 && jobs[0]?.runnable ? jobs[0] : undefined;
    const action: NowAction = phase === 'needsYou' ? (run.pane ? 'answer' : null)
      : phase === 'failed' ? (run.pane ? 'open' : null)
      : phase === 'startFailed' ? (job ? 'runAgain' : null)
      : null;
    const usage = phase === 'startFailed' && run.budget === true;
    cards.push({ run, phase, action, cancellable: phase === 'waitingTurn', usage, ...(action === 'runAgain' && job ? { jobKey: job.key } : {}) });
  }
  return cards.sort((a, b) => order[a.phase] - order[b.phase] || b.run.at.localeCompare(a.run.at));
}

/** MC-442: sentences a new person may pick, change and send (picking one fills the input; nothing is sent). */
export const exampleKeys = ['botHome.example.summary', 'botHome.example.receipts', 'botHome.example.notice'] as const;

/** MC-440: what 이번만 건너뛰기 offers for a job: its coming fire to skip (`skip`), the skipped one to take back (`undo`), or nothing (no
 *  coming fire, or it does not run on its own). */
export function skipOffer(job: Pick<BotHomeJob, 'schedule' | 'next' | 'runnable' | 'skipped'>): { kind: 'skip' | 'undo'; at: string } | null {
  if (!job.schedule) return null;
  if (job.skipped) return { kind: 'undo', at: job.skipped };
  return job.next && job.runnable ? { kind: 'skip', at: job.next } : null;
}
