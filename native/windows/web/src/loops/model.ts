// MC-119: pure rules for the loop sidebar tab, detail view, pane band, and create sheet.
import type { Translate } from '../i18n/locale';
import type { WorktreeStatus } from '../pane/worktree';
import type { WizardAgent } from '../shell/botWizardRules';
import type {
  Criterion, CriterionCheck, CriterionLevel, LoopImprovement, LoopJudgement, LoopLens, LoopLimits, LoopProposal, LoopRecord, LoopStartArgs,
  WorkspaceLoopStartArgs,
} from './types';

export type LoopGroup = 'waiting' | 'running' | 'finished' | 'completed';
export const loopGroups: readonly LoopGroup[] = ['waiting', 'running', 'finished', 'completed'];

export type LoopTone = 'wait' | 'run' | 'done' | 'err' | 'stop';

export const loopGroupKeys: Record<LoopGroup, string> = {
  waiting: 'loop.ui.group.waiting',
  running: 'loop.ui.group.running',
  finished: 'loop.ui.group.finished',
  completed: 'loop.ui.group.completed',
};

const knownStopKeys: Readonly<Record<string, string>> = {
  passed: 'loop.ui.stop.passed',
  maxIterations: 'loop.ui.stop.maxIterations',
  maxMinutes: 'loop.ui.stop.maxMinutes',
  maxCost: 'loop.ui.stop.maxCost',
  budget: 'loop.ui.stop.budget',
  sameFailure: 'loop.ui.stop.sameFailure',
  person: 'loop.ui.stop.person',
  repairEnded: 'loop.ui.stop.repairEnded',
  paneClosed: 'loop.ui.stop.paneClosed',
  criterionUnrunnable: 'loop.ui.stop.criterionUnrunnable',
  prepareFailed: 'loop.ui.stop.prepareFailed',
};

const knownGuardKeys: Readonly<Record<string, string>> = {
  testsRemoved: 'loop.ui.guard.testsRemoved',
  skipAdded: 'loop.ui.guard.skipAdded',
  protectedChanged: 'loop.ui.guard.protectedChanged',
  noNewTest: 'loop.ui.guard.noNewTest',
  branchChanged: 'loop.ui.guard.branchChanged',
};

const knownPhaseKeys: Readonly<Record<string, string>> = {
  prepare: 'loop.ui.phase.prepare',
  build: 'loop.ui.phase.build',
  verify: 'loop.ui.phase.verify',
  repair: 'loop.ui.phase.repair',
  judge: 'loop.ui.phase.judge',
  improve: 'loop.ui.phase.improve',
  done: 'loop.ui.phase.done',
};

/** Whether a loop has reached a terminal state. */
export function isFinished(loop: Pick<LoopRecord, 'state'>): boolean {
  return loop.state === 'passed' || loop.state === 'failed' || loop.state === 'stopped';
}

/** Whether a loop has any anti-gaming guard flag raised. */
export function hasGuardFlags(loop: Pick<LoopRecord, 'guard'>): boolean {
  return (loop.guard?.flags?.length ?? 0) > 0;
}

/**
 * Which sidebar group a loop belongs to:
 * - finished: passed / failed / stopped
 * - completed (완료): finished and completed by the person (MC-249)
 * - waiting (나를 기다림): paused, the one state that needs the person
 * - running (도는 중): running, guard flags or not (the driver repairs those itself, so they need no one)
 */
export function loopGroup(loop: Pick<LoopRecord, 'state' | 'guard' | 'completedAt'>): LoopGroup | null {
  if (loop.state === 'draft') return null;
  // MC-249: completed by the person (루프 완료): kept apart, to be deleted from there.
  if (loop.completedAt && isFinished(loop)) return 'completed';
  if (isFinished(loop)) return 'finished';
  if (loop.state === 'paused') return 'waiting';
  return 'running';
}

/** Loops grouped in order (waiting, running, finished), omitting empty groups. */
export function groupLoops(loops: readonly LoopRecord[]): { group: LoopGroup; loops: LoopRecord[] }[] {
  return loopGroups
    .map((group) => ({ group, loops: loops.filter((loop) => loopGroup(loop) === group) }))
    .filter((entry) => entry.loops.length > 0);
}

/** Counts per group for the sidebar tab badge and tooltip. */
export function loopCounts(loops: readonly LoopRecord[]): { waiting: number; running: number; finished: number; completed: number; total: number } {
  let waiting = 0;
  let running = 0;
  let finished = 0;
  let completed = 0;
  for (const loop of loops) {
    const g = loopGroup(loop);
    if (g === 'waiting') waiting += 1;
    else if (g === 'running') running += 1;
    else if (g === 'finished') finished += 1;
    else if (g === 'completed') completed += 1;
  }
  return { waiting, running, finished, completed, total: waiting + running + finished + completed };
}

/** Whether a loop matches the sidebar search query. */
export function loopMatches(loop: LoopRecord, search: string): boolean {
  const words = search.trim().toLowerCase();
  if (words.length === 0) return true;
  const hay = [
    loop.title,
    loop.goal,
    loop.stopReason ?? '',
    ...loop.criteria.flatMap((c) => [c.text, c.check.name ?? '', c.check.command ?? '']),
  ];
  return hay.some((part) => part.toLowerCase().includes(words));
}

/** The active loop (running or paused) driving a pane, derived from the loops list (at most one per pane). */
export function activeLoopForPane(loops: readonly LoopRecord[], paneId: string): LoopRecord | undefined {
  return loops.find((loop) => loop.paneId === paneId && (loop.state === 'running' || loop.state === 'paused'));
}

/** The limits the host accepts, [lowest, highest] (mighty-delegation Limits::checked). */
export const LOOP_LIMITS = { iterations: [1, 50], minutes: [1, 24 * 60], costUsd: [0.1, 500] } as const;

/**
 * Whether a pane's composer offers ↻ 될 때까지 반복… (its send menus and ⌥⌘Enter / Ctrl+Alt+Enter): loops on, an agent pane of its own
 * (not a shell, not a delegated child), not busy and not already driven by a loop — the host refuses those, so the sheet would only end
 * in an error after the goal and criteria were filled in.
 */
export function loopEntryAllowed(pane: {
  loopsEnabled: boolean;
  kind: string;
  hasPills: boolean;
  parentSessionId?: string | null;
  busy: boolean;
  hasLoop: boolean;
}): boolean {
  return pane.loopsEnabled && pane.kind !== 'shell' && pane.hasPills && !pane.parentSessionId && !pane.busy && !pane.hasLoop;
}

/** Current iteration number and configured maximum. */
export function iterationProgress(loop: Pick<LoopRecord, 'iterations' | 'limits'>): { current: number; max: number } {
  const current = loop.iterations.reduce((highest, item) => Math.max(highest, item.n), loop.iterations.length);
  return { current, max: Math.max(1, loop.limits.maxIterations) };
}

/** Clamped 0–1 share of a meter (iterations, cost, etc.). */
export function meterFraction(used: number, max: number): number {
  if (!(max > 0) || !Number.isFinite(used)) return 0;
  return Math.max(0, Math.min(1, used / max));
}

/** Formats spent USD with two decimals (`$1.20`). */
export function formatUsd(amount: number): string {
  const safe = Number.isFinite(amount) && amount >= 0 ? amount : 0;
  return '$' + safe.toFixed(2);
}

/** Formats a USD limit concisely (`$5` for whole dollars, `$5.50` otherwise). */
export function formatLimitUsd(amount: number): string {
  const safe = Number.isFinite(amount) && amount >= 0 ? amount : 0;
  return Number.isInteger(safe) ? '$' + String(safe) : '$' + safe.toFixed(2);
}

/** Whole elapsed minutes from `startedAt` to `finishedAt` (or `now`), clamped at 0. */
export function elapsedMinutes(startedAt: string, finishedAt?: string | null, now = Date.now()): number {
  const start = Date.parse(startedAt);
  if (Number.isNaN(start)) return 0;
  const end = finishedAt ? Date.parse(finishedAt) : now;
  if (Number.isNaN(end)) return 0;
  return Math.max(0, Math.floor((end - start) / 60_000));
}

/** MC-149: whole minutes the loop was driven, the time it was paused left out: what its limit is measured against. */
export function drivenMinutes(loop: Pick<LoopRecord, 'state' | 'startedAt' | 'finishedAt' | 'activeMinutes' | 'activeAt'>, now = Date.now()): number {
  if (loop.activeMinutes === undefined) return elapsedMinutes(loop.startedAt, loop.finishedAt, now);
  const counted = loop.activeAt ? Date.parse(loop.activeAt) : NaN;
  const since = loop.state === 'running' && !Number.isNaN(counted) ? Math.max(0, now - counted) / 60_000 : 0;
  return Math.max(0, Math.floor(loop.activeMinutes + since));
}

/** MC-150: a loop that is not finished and has run past the time it was to warn at (it goes on all the same). */
export function ranLong(loop: Pick<LoopRecord, 'state' | 'startedAt' | 'finishedAt' | 'activeMinutes' | 'activeAt' | 'limits'>, now = Date.now()): boolean {
  return (loop.state === 'running' || loop.state === 'paused') && loop.limits.maxMinutes > 0 && drivenMinutes(loop, now) >= loop.limits.maxMinutes;
}

/** Formats a minute count using `loop.ui.duration.*` keys. */
export function formatMinutes(minutes: number, t: Translate): string {
  const safe = Math.max(0, Math.floor(minutes));
  if (safe < 60) return t('loop.ui.duration.minutes', { n: safe });
  const hours = Math.floor(safe / 60);
  const rem = safe % 60;
  if (rem === 0) return t('loop.ui.duration.hours', { n: hours });
  return t('loop.ui.duration.hoursMinutes', { h: hours, m: rem });
}

/** Formats an iteration's duration in milliseconds or seconds/minutes. */
export function formatDurationMs(durationMs: number | null | undefined): string | null {
  if (typeof durationMs !== 'number' || !Number.isFinite(durationMs) || durationMs < 0) return null;
  if (durationMs < 10_000) return (Math.round(durationMs / 100) / 10).toFixed(1) + 's';
  const secs = Math.round(durationMs / 1000);
  if (secs < 60) return secs + 's';
  return `${Math.floor(secs / 60)}m ${String(secs % 60).padStart(2, '0')}s`;
}

/** First failing criterion of a loop, if any. */
export function firstFailingCriterion(loop: Pick<LoopRecord, 'criteria'>): Criterion | undefined {
  return loop.criteria.find((criterion) => criterion.status === 'failed');
}

/** Localized label for a stop reason (falls back to the raw host string when unknown). */
export function stopReasonWords(reason: string | null | undefined, t: Translate): string {
  if (!reason) return '';
  const key = knownStopKeys[reason];
  return key ? t(key) : reason;
}

const knownPauseKeys: Readonly<Record<string, string>> = {
  appClosed: 'loop.ui.pause.appClosed',
  checkTimedOut: 'loop.ui.pause.checkTimedOut',
  guardLost: 'loop.ui.pause.guardLost',
  judgeRejected: 'loop.ui.pause.judgeRejected',
  judgeWithheld: 'loop.ui.pause.judgeWithheld',
  restoreFailed: 'loop.ui.pause.restoreFailed',
  filesChanged: 'loop.ui.pause.filesChanged',
  usageLimit: 'loop.ui.pause.usageLimit',
  accountSwitch: 'loop.ui.pause.accountSwitch',
  repoConfig: 'loop.ui.pause.repoConfig',
  proposal: 'loop.ui.pause.proposal',
};

/** MC-227: agents eligible for in-place usage-limit continuation (matches USAGE_LIMIT_PROVIDERS). */
export const loopFallbackAgents: readonly { id: string; label: string }[] = [
  { id: 'claude', label: 'Claude' },
  { id: 'codex', label: 'Codex' },
  { id: 'gemini', label: 'Antigravity' },
];

/** MC-227: whether `provider` participates in usage-limit detection & continuation (`claude`, `codex`, `gemini`). */
export function supportsLoopUsageLimitFallback(provider: string | null | undefined): boolean {
  return typeof provider === 'string' && loopFallbackAgents.some((a) => a.id === provider);
}

/**
 * MC-227: computes the selectable explicit fallback agent options for a loop while keeping any currently saved explicit agent
 * visible (so `<select>` never silently falls back to displaying "Auto" when that agent is temporarily signed out), and reports
 * whether any other ready (installed & signed-in) agent exists.
 */
export function buildLoopFallbackOptions(
  wizardAgents: readonly { id: string; label: string; available?: boolean | null; signedIn?: boolean }[] | null,
  currentProvider: string,
  savedFallback: string | null | undefined,
): { options: { id: string; label: string }[]; noneReady: boolean } {
  const saved = savedFallback?.trim() ?? '';
  if (!wizardAgents) {
    const options = loopFallbackAgents.filter((a) => a.id !== currentProvider || a.id === saved).map((a) => ({ ...a }));
    return { options, noneReady: false };
  }
  const ready = wizardAgents.filter(
    (a) => supportsLoopUsageLimitFallback(a.id) && a.id !== currentProvider && a.available !== false && a.signedIn === true,
  );
  const options: { id: string; label: string }[] = ready.map((a) => ({ id: a.id, label: a.label }));
  if (saved && saved !== 'auto' && saved !== 'off' && supportsLoopUsageLimitFallback(saved) && !options.some((o) => o.id === saved)) {
    const label =
      wizardAgents.find((a) => a.id === saved)?.label
      ?? loopFallbackAgents.find((a) => a.id === saved)?.label
      ?? saved;
    options.push({ id: saved, label });
  }
  return { options, noneReady: ready.length === 0 };
}

/** MC-132 / MC-227: why a paused loop paused by itself ('' when the person paused it). */
export function pauseReasonWords(
  loop: Pick<LoopRecord, 'state' | 'pauseReason'> & Partial<Pick<LoopRecord, 'limitResetsAt'>>,
  t: Translate,
): string {
  if (loop.state !== 'paused' || !loop.pauseReason) return '';
  if (loop.pauseReason === 'usageLimit' && loop.limitResetsAt && loop.limitResetsAt.trim() !== '') {
    return t('loop.ui.pause.usageLimitWithReset', { reset: loop.limitResetsAt.trim() });
  }
  const key = knownPauseKeys[loop.pauseReason];
  return key ? t(key) : loop.pauseReason;
}

/** MC-145: what a passed loop's bot leaves the person to do: review and merge, nothing (merged), or nothing here (its pane is closed). */
export type LoopReview = 'open' | 'merged' | 'closed';

export function loopReview(loop: Pick<LoopRecord, 'bot' | 'state' | 'mergedCommit' | 'iterations' | 'improvements' | 'limitRuns'>, paneOpen: boolean): LoopReview | null {
  if (!loop.bot || loop.state !== 'passed') return null;
  if (loop.mergedCommit) return 'merged';
  // MC-153 / MC-230: include usage-limit interrupted runs so edits made before a usage-limit pause still await merge.
  if (![...loop.iterations, ...(loop.improvements ?? []), ...(loop.limitRuns ?? [])].some((turn) => turn.changedFiles > 0)) return null;
  return paneOpen ? 'open' : 'closed';
}

/** MC-203: the bot pane's merge the loop report offers for its worktree as the host read it: 커밋하고 병합 while files are changed,
 *  병합 while commits are ahead; none before the host read it, while it works, or with nothing left to merge. */
export function loopMergeAction(status: Pick<WorktreeStatus, 'known' | 'ahead' | 'changed' | 'busy'> | null): 'merge' | 'commitMerge' | null {
  if (!status || !status.known || status.busy) return null;
  if (status.changed > 0) return 'commitMerge';
  return status.ahead > 0 ? 'merge' : null;
}

/** MC-206: the last merge from the report or the bar was refused for a conflict: the bot can be asked to resolve it (the bar's 충돌 해결 요청). */
export function loopOffersResolve(status: Pick<WorktreeStatus, 'known' | 'ahead' | 'changed' | 'busy' | 'conflict'> | null): boolean {
  return !!status && status.conflict && !status.busy && (!status.known || status.ahead > 0 || status.changed > 0);
}

/** MC-207: the loop whose own bot works in pane `paneId` (MC-135), the newest when there were several; none for any other pane. */
export function loopOfBotPane(loops: readonly LoopRecord[], paneId: string): LoopRecord | undefined {
  let found: LoopRecord | undefined;
  for (const loop of loops) {
    if (loop.bot && loop.paneId === paneId && (!found || loop.startedAt > found.startedAt)) found = loop;
  }
  return found;
}

/** MC-208: a loop the person stopped, or whose turn ended badly, goes on from its report (checked first, then repaired) while its pane is
 *  there: the host's `resumable_end`. MC-456: so does one that used all its rounds (다시 돌리기), with as many rounds again. */
export function loopContinues(loop: Pick<LoopRecord, 'state' | 'stopReason' | 'completedAt'>, paneOpen: boolean): boolean {
  // MC-249: a completed loop (루프 완료) only waits to be deleted; it never runs again.
  return paneOpen && !loop.completedAt && (loop.state === 'stopped' || loop.state === 'failed')
    && (loop.stopReason === 'person' || loop.stopReason === 'repairEnded' || loop.stopReason === 'maxIterations');
}

/** MC-456: a loop that goes on because it used all its rounds is run again (다시 돌리기) rather than continued. */
export function loopRunsAgain(loop: Pick<LoopRecord, 'state' | 'stopReason' | 'completedAt'>, paneOpen: boolean): boolean {
  return loopContinues(loop, paneOpen) && loop.stopReason === 'maxIterations';
}

/** MC-456: how many more rounds 다시 돌리기 gives: the rounds the loop started with (`LoopRecord::rounds_per_run`). */
export function roundsPerRun(loop: Pick<LoopRecord, 'limits' | 'roundBudget'>): number {
  return Math.max(1, loop.roundBudget ?? loop.limits.maxIterations);
}

/** MC-191: whether a finished loop's bot may hold unmerged changes to discard, beside merging them. */
export function offersDiscard(loop: Pick<LoopRecord, 'bot' | 'state' | 'mergedCommit' | 'iterations' | 'improvements'>, paneOpen: boolean): boolean {
  return Boolean(loop.bot) && paneOpen && isFinished(loop) && !loop.mergedCommit
    && [...loop.iterations, ...(loop.improvements ?? [])].some((turn) => turn.changedFiles > 0);
}

// ── What a running loop does now (MC-141) ────────────────────────────────────

export type LoopStage = 'prepare' | 'baseline' | 'work' | 'check' | 'judge' | 'improve';

const stageOfStep: Readonly<Record<string, LoopStage>> = {
  prepare: 'prepare', baseline: 'baseline', build: 'work', repair: 'work', improve: 'improve', check: 'check', recheck: 'check', judge: 'judge',
};

/** The stages this loop goes through, in order, and the one it is at (an improvement's own checks are still the improving). */
export function loopStages(loop: LoopRecord): { stage: LoopStage; at: 'done' | 'now' | 'later' }[] {
  const stages: LoopStage[] = [];
  if (loop.bot) stages.push('prepare');
  stages.push('baseline', 'work', 'check');
  if (loop.judge) stages.push('judge');
  if (loop.improve) stages.push('improve');
  const improving = (loop.improvements ?? []).some((i) => i.outcome === 'running');
  // MC-573: a look for proposals belongs to what it comes before: the work, or once there is some, its improving.
  const proposing: LoopStage | undefined = loop.progress?.step === 'propose' ? (loop.iterations.length > 0 ? 'improve' : 'work') : undefined;
  const now = loop.progress ? (improving ? 'improve' : proposing ?? stageOfStep[loop.progress.step]) : undefined;
  const index = now ? stages.indexOf(now) : -1;
  return stages.map((stage, i) => ({ stage, at: index < 0 || i > index ? 'later' : i === index ? 'now' : 'done' }));
}

/** An elapsed time as it runs: seconds, then minutes and seconds, then hours and minutes. */
export function formatElapsed(ms: number, t: Translate): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  if (seconds < 60) return t('loop.ui.progress.seconds', { n: seconds });
  if (seconds < 3600) return t('loop.ui.progress.minutesSeconds', { m: Math.floor(seconds / 60), s: seconds % 60 });
  return formatMinutes(Math.floor(seconds / 60), t);
}

/** Milliseconds from `since` to `now`; null when `since` is no time. */
export function sinceMs(since: string | undefined, now: number): number | null {
  const start = since ? Date.parse(since) : NaN;
  return Number.isNaN(start) ? null : Math.max(0, now - start);
}

/** The check that runs now, if one does. */
export function runningCheck(loop: LoopRecord) {
  return loop.progress?.checks?.find((c) => c.state === 'running');
}

/** What a running loop does, in words; '' when it is not known (paused, finished, or an app that does not tell). */
/** MC-352: what the loop is doing is shown while it runs, and while its merge step checks the criteria again (a passed loop). */
export function progressShown(loop: Pick<LoopRecord, 'state' | 'mergeStep'>): boolean {
  return loop.state === 'running' || loop.mergeStep?.stage === 'checking';
}

export function progressWords(loop: LoopRecord, t: Translate): string {
  const progress = loop.progress;
  if (!progress || !progressShown(loop)) return '';
  const improving = (loop.improvements ?? []).find((i) => i.outcome === 'running');
  const checks = progress.checks ?? [];
  const done = checks.filter((c) => c.state === 'passed' || c.state === 'failed').length;
  switch (progress.step) {
    case 'prepare': return t('loop.ui.progress.prepare');
    case 'baseline': return `${t('loop.ui.progress.baseline')} ${done}/${checks.length}`;
    case 'build': return t('loop.ui.progress.build');
    case 'repair': return t('loop.ui.progress.repair', { n: iterationProgress(loop).current });
    case 'improve': return t('loop.ui.progress.improve', { lens: improving ? improvementName(loop, improving, t) : '' });
    case 'check': {
      const words = t('loop.ui.progress.check', { done, total: checks.length });
      return improving ? `${improvementName(loop, improving, t)} · ${words}` : words;
    }
    case 'recheck': return t('loop.ui.progress.recheck');
    case 'judge': return progress.agent ? t('loop.ui.progress.judgeBy', { agent: judgeName(progress.agent) }) : t('loop.ui.progress.judge');
    case 'propose': return progress.agent ? t('loop.ui.progress.proposeBy', { agent: judgeName(progress.agent) }) : t('loop.ui.progress.propose');
    default: return progress.step;
  }
}

// Trojan-Source Bidi overrides/isolates and C0/C1 control characters (excluding \t, \n, \r).
const DISPLAY_CONTROL_BIDI_RE = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F\u061C\u200E\u200F\u202A-\u202E\u2066-\u2069]/g;

/** Counts queued (undelivered) peer agent status notes on an active loop so sidebar/band surfaces unread messages at a glance. */
export function unreadAgentNotesCount(loop: Pick<LoopRecord, 'state' | 'agentNotes'>): number {
  if (isFinished(loop) || !loop.agentNotes || loop.agentNotes.length === 0) return 0;
  return loop.agentNotes.reduce((sum, note) => sum + (note.delivered ? 0 : 1), 0);
}

/** Strips Trojan-Source Bidi override and non-printing control chars from untrusted display strings (paths, branches, stdout lines, notes). */
export function sanitizeDisplayText(text: string): string {
  return text.replace(DISPLAY_CONTROL_BIDI_RE, '');
}

/** Explains *why* the running loop is currently at its active step, so developers see the reason at a glance. */
export function whyProgressNow(loop: LoopRecord, t: Translate): string {
  const progress = loop.progress;
  if (!progress || loop.state !== 'running') return '';
  const improving = (loop.improvements ?? []).find((i) => i.outcome === 'running');
  switch (progress.step) {
    case 'prepare': return t('loop.ui.progress.why.prepare');
    case 'baseline': return t('loop.ui.progress.why.baseline');
    case 'build': return t('loop.ui.progress.why.build');
    case 'check': return t('loop.ui.progress.why.check');
    case 'recheck': return t('loop.ui.progress.why.recheck');
    case 'judge': return t('loop.ui.progress.why.judge');
    case 'propose': return t('loop.ui.progress.why.propose');
    case 'improve': return improving?.proposal
      ? t('loop.ui.round.why.proposal')
      : t('loop.ui.progress.why.improve', { lens: improving ? lensWords(improving.lens, t) : '' });
    case 'repair': {
      const prev = [...loop.iterations].reverse().find((it) => it.outcome !== 'running');
      if (prev && prev.failed.length > 0) {
        return t('loop.ui.round.why.failed', { names: prev.failed.map((id) => failedCriterionLabel(id, loop.criteria)).join(', ') });
      }
      const latestJudge = (loop.judgements ?? [])[(loop.judgements?.length ?? 0) - 1];
      if (latestJudge?.verdict === 'notMet') return t('loop.ui.round.why.judge');
      const flag = loop.guard?.flags?.[0];
      if (flag) return t('loop.ui.round.why.guard', { flag: guardFlagWords(flag, t) });
      return t('loop.ui.round.why.repair');
    }
    default: return '';
  }
}

/** What the host keeps of one note (`MAXIMUM_AGENT_NOTE_CHARS` in mighty-delegation): the note box stops there, so nothing typed is cut without a word (MC-245). */
export const MAXIMUM_AGENT_NOTE_CHARS = 500;

const pauseGuideKeys: Readonly<Record<string, string>> = {
  usageLimit: 'loop.ui.pause.guide.usageLimit',
  judgeRejected: 'loop.ui.pause.guide.judgeRejected',
  judgeWithheld: 'loop.ui.pause.guide.judgeWithheld',
  checkTimedOut: 'loop.ui.pause.guide.checkTimedOut',
  filesChanged: 'loop.ui.pause.guide.filesChanged',
  guardLost: 'loop.ui.pause.guide.guardLost',
  restoreFailed: 'loop.ui.pause.guide.restoreFailed',
  accountSwitch: 'loop.ui.pause.guide.accountSwitch',
  repoConfig: 'loop.ui.pause.guide.repoConfig',
  proposal: 'loop.ui.pause.guide.proposal',
};

/**
 * Guided next-step locale key explaining what to do when a loop is paused. A loop paused at its usage limit names
 * the fallback switch only when the screen draws one (`fallbackOffered`; it needs the 실험실 handoff experiment, a
 * provider that supports it and a local workspace). Without it the guide only says to wait (MC-245).
 */
export function pauseGuideKey(loop: Pick<LoopRecord, 'pauseReason'>, fallbackOffered = false): string {
  const reason = loop.pauseReason ?? '';
  if (reason === 'usageLimit' && !fallbackOffered) return 'loop.ui.pause.guide.usageLimitWait';
  return Object.hasOwn(pauseGuideKeys, reason) ? pauseGuideKeys[reason]! : 'loop.ui.pause.guide.manual';
}

/** The one line the lists and the band show: what it does, the check that runs, and for how long. */
export function progressLine(loop: LoopRecord, t: Translate, now: number): string {
  const words = progressWords(loop, t);
  if (!words) return '';
  const check = runningCheck(loop);
  const name = check ? failedCriterionLabel(check.id, loop.criteria) : '';
  const ms = sinceMs(check?.startedAt ?? loop.progress?.since, now);
  // Whole minutes here: a line in a list is not redrawn every second.
  const time = ms === null ? '' : t('loop.ui.progress.for', { time: formatMinutes(Math.floor(ms / 60_000), t) });
  return [words, name, ms !== null && ms >= 60_000 ? time : ''].filter(Boolean).join(' · ');
}

// ── After a pass (MC-137, MC-138) ─────────────────────────────────────────────

/** The points of view an improvement can look from, in the order they run. */
export const loopLenses: readonly LoopLens[] = ['security', 'correctness', 'performance', 'ux'];
/** The most rounds of improvement the host takes (mighty-delegation MAXIMUM_IMPROVE_ROUNDS). */
export const MAXIMUM_IMPROVE_ROUNDS = 3;
/** The agents that can judge read-only (the host's advisor.rs ADVISORS), with the names they go by. */
export const loopJudges: readonly { id: string; label: string }[] = [
  { id: 'claude', label: 'Claude' },
  { id: 'codex', label: 'Codex' },
  { id: 'gemini', label: 'Gemini' },
  { id: 'pi', label: 'Pi' },
];

/** What the sheet asks for after a pass. */
export interface LoopAfter {
  lenses: LoopLens[];
  rounds: number;
  judge: string;
  /** MC-573: whether better ways are looked for and proposed: each asked about, all accepted, or none. */
  propose?: 'ask' | 'auto' | 'off';
  /** The person's rubric for the judge: what "reached" means beyond the goal's words. Sent only with a judge. */
  rubric?: string;
}

/** The longest rubric the host takes (loops.rs RUBRIC_CHARS); the field stops typing there. */
export const RUBRIC_CHARS = 6_000;

export const defaultAfter: LoopAfter = { lenses: [...loopLenses], rounds: 1, judge: 'auto', propose: 'ask', rubric: '' };

/** Ticks or unticks a lens, keeping the order they run in. */
export function toggleLens(after: LoopAfter, lens: LoopLens): LoopAfter {
  const on = after.lenses.includes(lens);
  return { ...after, lenses: loopLenses.filter((l) => (l === lens ? !on : after.lenses.includes(l))) };
}

export function lensWords(lens: string, t: Translate): string {
  return (loopLenses as readonly string[]).includes(lens) ? t(`loop.ui.lens.${lens}`) : lens;
}

/** MC-573: an improvement's name: the accepted proposal it carries out, else the point of view it looked from. */
export function improvementName(loop: Pick<LoopRecord, 'proposals'>, improvement: Pick<LoopImprovement, 'lens' | 'proposal'>, t: Translate): string {
  const proposal = improvement.proposal ? loop.proposals?.items?.find((p) => p.id === improvement.proposal) : undefined;
  return proposal ? sanitizeDisplayText(proposal.title) : lensWords(improvement.lens, t);
}

/** An improvement's own key: a round may carry out several proposals from the same point of view. */
export function improvementKey(improvement: Pick<LoopImprovement, 'round' | 'lens' | 'proposal'>): string {
  return `m${improvement.round}-${improvement.lens}${improvement.proposal ? `-${improvement.proposal}` : ''}`;
}

/** MC-573: the proposals that wait for the person's word now. */
export function waitingProposals(loop: Pick<LoopRecord, 'state' | 'pauseReason' | 'proposals'>): LoopProposal[] {
  return loop.state === 'paused' && loop.pauseReason === 'proposal' ? (loop.proposals?.items ?? []).filter((p) => p.status === 'waiting') : [];
}

/** MC-573: how a proposal was answered. */
export function proposalChip(proposal: Pick<LoopProposal, 'status' | 'auto'>, t: Translate): { label: string; tone: LoopTone } {
  switch (proposal.status) {
    case 'waiting': return { label: t('loop.ui.propose.chip.waiting'), tone: 'wait' };
    case 'accepted': return { label: t(proposal.auto ? 'loop.ui.propose.chip.auto' : 'loop.ui.propose.chip.accepted'), tone: 'done' };
    case 'declined': return { label: t('loop.ui.propose.chip.declined'), tone: 'stop' };
    default: return { label: proposal.status, tone: 'stop' };
  }
}

/** MC-573: when a look for proposals came: before the work, or in a round of improvement. */
export function proposalStageWords(at: Pick<LoopProposal, 'stage' | 'round'>, t: Translate): string {
  return at.stage === 'improve' ? t('loop.ui.propose.stage.improve', { n: at.round }) : t('loop.ui.propose.stage.direction');
}

/** MC-573: the agent 자동 asks first: the first one ready that does not do the work, else the working one; null when none is known to be ready. */
export function autoJudge(agents: readonly Pick<WizardAgent, 'id' | 'available' | 'signedIn'>[], working: string): string | null {
  const ready = loopJudges.map((j) => j.id).filter((id) => agents.some((a) => a.id === id && a.available !== false && a.signedIn === true));
  return ready.find((id) => id !== working) ?? ready[0] ?? null;
}

const improvementOutcomes: Readonly<Record<string, { key: string; tone: LoopTone }>> = {
  running: { key: 'loop.ui.improve.outcome.running', tone: 'run' },
  kept: { key: 'loop.ui.improve.outcome.kept', tone: 'done' },
  reverted: { key: 'loop.ui.improve.outcome.reverted', tone: 'wait' },
  nothing: { key: 'loop.ui.improve.outcome.nothing', tone: 'stop' },
  unfinished: { key: 'loop.ui.improve.outcome.unfinished', tone: 'wait' },
};

export function improvementChip(improvement: Pick<LoopImprovement, 'outcome'>, t: Translate): { label: string; tone: LoopTone } {
  const known = improvementOutcomes[improvement.outcome];
  return known ? { label: t(known.key), tone: known.tone } : { label: improvement.outcome, tone: 'stop' };
}

const improveEnds: readonly string[] = ['rounds', 'nothingKept', 'maxMinutes', 'budget', 'turnEnded', 'noSnapshot'];

/** Why the improvements ended. */
export function improveEndWords(end: string | null | undefined, t: Translate): string {
  if (!end) return '';
  return improveEnds.includes(end) ? t(`loop.ui.improve.end.${end}`) : end;
}

const verdicts: Readonly<Record<string, { key: string; tone: LoopTone }>> = {
  met: { key: 'loop.ui.judge.met', tone: 'done' },
  notMet: { key: 'loop.ui.judge.notMet', tone: 'err' },
  unavailable: { key: 'loop.ui.judge.unavailable', tone: 'wait' },
  // MC-218: no judgement because of what the work holds (an SSH folder too large to hand over): shown as one missing; the loop paused.
  withheld: { key: 'loop.ui.judge.unavailable', tone: 'wait' },
};

/** MC-218: whether a judgement is none at all ('unavailable', or 'withheld' by what the work holds), never a pass. */
export function noJudgement(verdict: LoopJudgement['verdict'] | undefined): boolean {
  return verdict === 'unavailable' || verdict === 'withheld';
}

/** A judgement's chip. No judgement is said as one that is missing, never as a pass. */
export function verdictChip(judgement: Pick<LoopJudgement, 'verdict'>, t: Translate): { label: string; tone: LoopTone } {
  const known = verdicts[judgement.verdict];
  return known ? { label: t(known.key), tone: known.tone } : { label: judgement.verdict, tone: 'wait' };
}

export function judgeName(agent: string | null | undefined): string {
  return loopJudges.find((j) => j.id === agent)?.label ?? agent ?? '';
}

/** Localized label for a guard flag (falls back to the raw host string when unknown). */
export function guardFlagWords(flag: string, t: Translate): string {
  const key = knownGuardKeys[flag];
  return key ? t(key) : flag;
}

/** Localized label for a loop phase. */
export function phaseWords(phase: string | null | undefined, t: Translate): string {
  if (!phase) return '';
  const key = knownPhaseKeys[phase];
  return key ? t(key) : phase;
}

/** State chip label key and visual tone for a loop. */
export function stateChip(loop: Pick<LoopRecord, 'state' | 'guard' | 'pausing'>, t: Translate): { label: string; tone: LoopTone } {
  if (loop.state === 'passed') return { label: t('loop.ui.state.passed'), tone: 'done' };
  if (loop.state === 'failed') return { label: t('loop.ui.state.failed'), tone: 'err' };
  if (loop.state === 'stopped') return { label: t('loop.ui.state.stopped'), tone: 'stop' };
  if (loop.state === 'paused') return { label: t('loop.ui.state.paused'), tone: 'wait' };
  if (loop.pausing) return { label: t('loop.ui.state.pausing'), tone: 'wait' };
  if (hasGuardFlags(loop)) return { label: t('loop.ui.state.guard'), tone: 'wait' };
  return { label: t('loop.ui.state.running'), tone: 'run' };
}

/** MC-248: how many times the bot is asked to resolve or repair before the merge step stops (the host's MERGE_ATTEMPTS). */
export const MERGE_ATTEMPTS = 3;

/** MC-248: the merge step is under way (the bot resolves or repairs, the criteria are checked, or it is being merged). */
export function mergeStepActive(loop: Pick<LoopRecord, 'mergeStep'>): boolean {
  return !!loop.mergeStep && loop.mergeStep.stage !== 'stuck';
}

/** MC-248: the four stages shown in order; a stuck step stays on the stage it reached last, as far as it can be told. */
export const MERGE_STAGES = ['resolving', 'checking', 'repairing', 'merging'] as const;

/** MC-248: what the merge step says now (one line), or null when there is no step. */
export function mergeStepLine(loop: Pick<LoopRecord, 'mergeStep' | 'criteria'>, base: string, t: Translate): string | null {
  const step = loop.mergeStep;
  if (!step) return null;
  const max = MERGE_ATTEMPTS;
  switch (step.stage) {
    case 'resolving': return t('loop.ui.merge.now.resolving', { base, attempt: step.attempt, max });
    case 'checking': return t('loop.ui.merge.now.checking');
    case 'repairing': {
      const line = t('loop.ui.merge.now.repairing', { attempt: step.attempt, max });
      const failed = (step.failed ?? []).map((id) => failedCriterionLabel(id, loop.criteria));
      return failed.length ? `${line} · ${t('loop.ui.merge.failed', { checks: failed.join(', ') })}` : line;
    }
    case 'merging': return t('loop.ui.merge.now.merging', { base });
    case 'stuck': {
      const reason = step.note === 'appClosed' ? t('loop.ui.merge.appClosed') : (step.note || '');
      const line = t('loop.ui.merge.stuck', { reason });
      // The contract's give-up carries the criteria that still failed: name them, as the repairing line does.
      const failed = (step.failed ?? []).map((id) => failedCriterionLabel(id, loop.criteria));
      return failed.length ? `${line} · ${t('loop.ui.merge.failed', { checks: failed.join(', ') })}` : line;
    }
  }
}

/** MC-231: the chip of a loop's row: one that passed says where its work is (waiting to be merged, or merged and left to finish). */
export function rowChip(loop: LoopRecord, paneOpen: boolean, t: Translate): { label: string; tone: LoopTone } {
  const review = loopReview(loop, paneOpen);
  if (review === 'open' && mergeStepActive(loop)) return { label: t('loop.ui.merge.chip'), tone: 'run' };
  if (review === 'open') return { label: t('loop.ui.state.mergeWaiting'), tone: 'wait' };
  if (review === 'merged') return { label: t('loop.ui.state.merged'), tone: 'done' };
  return stateChip(loop, t);
}

/** Resolves a criterion identifier from `iteration.failed` to a readable label. */
export function failedCriterionLabel(idOrName: string, criteria: readonly Criterion[]): string {
  const match = criteria.find((c) => c.id === idOrName || c.check.name === idOrName);
  return match ? (match.text || match.check.name || idOrName) : idOrName;
}

/** Short label for a criterion (prefers text, falls back to check name or id). */
export function criterionTitle(criterion: Criterion): string {
  return criterion.text.trim() || criterion.check.name?.trim() || criterion.id;
}

/**
 * One-line summary text for a sidebar loop row:
 * - iteration progress `n/max`
 * - contextual tail: guard flag, paused notice, first failing criterion, or stop reason
 */
export function loopRowText(loop: LoopRecord, t: Translate, now = Date.now()): { iterations: string; detail: string; cost: string } {
  const { current, max } = iterationProgress(loop);
  const iterations = t('loop.ui.iterationRatio', { n: current, max });
  // MC-132: a loop has no cost limit (for now); what it cost is shown, not measured against one.
  const cost = formatUsd(loop.costUsd);

  if (isFinished(loop)) {
    const reason = loop.stopReason && loop.stopReason !== 'passed' ? stopReasonWords(loop.stopReason, t) : '';
    const detail = reason ? `${iterations} · ${reason}` : `${iterations} · ${formatUsd(loop.costUsd)}`;
    return { iterations, detail, cost };
  }

  // MC-141: what it does now says more than what failed last.
  const long = ranLong(loop, now) ? ` · ${t('loop.ui.long.short', { time: formatMinutes(drivenMinutes(loop, now), t) })}` : '';
  const doing = progressLine(loop, t, now);
  if (doing) return { iterations, detail: `${doing} · ${iterations}${long}`, cost };

  if (hasGuardFlags(loop)) {
    const firstFlag = guardFlagWords(loop.guard.flags[0]!, t);
    return { iterations, detail: `${iterations} · ${firstFlag}`, cost };
  }

  if (loop.state === 'paused') {
    return { iterations, detail: `${iterations} · ${pauseReasonWords(loop, t) || t('loop.ui.row.pausedHint')}`, cost };
  }

  const failing = firstFailingCriterion(loop);
  if (failing) {
    return { iterations, detail: `${iterations} · ${t('loop.ui.row.failing', { name: criterionTitle(failing) })}`, cost };
  }

  const phase = phaseWords(loop.phase, t);
  return { iterations, detail: phase ? `${iterations} · ${phase}` : iterations, cost };
}

// ── Create-sheet logic ───────────────────────────────────────────────────────

export interface DraftCriterion {
  id: string;
  enabled: boolean;
  text: string;
  check: CriterionCheck;
  level: CriterionLevel | string;
  custom?: boolean;
}

export interface LoopDraftForm {
  goal: string;
  criteria: DraftCriterion[];
  maxIterations: string;
  maxMinutes: string;
  maxCostUsd: string;
}

export const defaultLimits: LoopLimits = { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 };

/** Builds editable form state from a `loopDraft` response and the composer's text. */
export function formFromDraft(draft: Partial<LoopRecord> | null | undefined, composerGoal: string): LoopDraftForm {
  const limits = draft?.limits ?? defaultLimits;
  // MC-130: tests are ticked; the quicker build, type and lint checks the host offers (L1 commands) start unticked, unless they are
  // all there is.
  const proposals = draft?.criteria ?? [];
  const hasTests = proposals.some((c) => c.level !== 'L1');
  const criteria: DraftCriterion[] = proposals.map((c, index) => ({
    id: c.id || `c${index + 1}`,
    enabled: !(hasTests && c.check.kind === 'command' && c.level === 'L1'),
    text: c.text || c.check.name || c.id || `c${index + 1}`,
    check: { ...c.check },
    level: c.level || 'L2',
  }));
  const goal = composerGoal.trim().length > 0 ? composerGoal : (draft?.goal ?? '');
  return {
    goal,
    criteria,
    maxIterations: String(limits.maxIterations ?? defaultLimits.maxIterations),
    maxMinutes: String(limits.maxMinutes ?? defaultLimits.maxMinutes),
    maxCostUsd: String(limits.maxCostUsd ?? defaultLimits.maxCostUsd),
  };
}

/** MC-130: a criterion's detail line, in small grey under its plain title: where it runs and what. */
export function criterionDetail(criterion: Pick<Criterion, 'check'>, t: Translate): string {
  const { kind, command, cwd, name } = criterion.check;
  // The web client is not told where or how a check runs (MC-522), so it says nothing of it.
  if (kind === 'checklist' || kind === '') return '';
  const place = cwd && cwd.trim() !== '' ? cwd : t('loop.ui.create.workspaceTop');
  if (command && command.trim() !== '') return `${place} · ${command}`;
  return kind === 'verifyConfig' ? `${t('loop.ui.create.verifyConfig')} · ${name ?? ''}`.trim() : place;
}

/** MC-130: a folder typed for a check, inside the workspace (`web`, `native/tauri`): '' for the workspace's top, null when it is
 * absolute or climbs out with `..`. */
export function normalizeCheckFolder(raw: string): string | null {
  const folder = raw.trim().replace(/\\/g, '/').replace(/^\.\//, '').replace(/\/+$/, '');
  if (folder === '' || folder === '.') return '';
  if (folder.startsWith('/') || /^[A-Za-z]:/.test(folder) || folder.split('/').includes('..')) return null;
  return folder;
}

/** Appends a criterion the person wrote in the sheet's three fields: what it checks in words (else the command), the command, and
 * the folder it runs in (empty: the workspace's top). A command that reads like a test is an L2 check, anything else L1. */
export function addCustomCriterion(
  form: LoopDraftForm,
  fields: { description: string; command: string; folder: string },
): { ok: true; form: LoopDraftForm } | { ok: false; errorKey: string } {
  const command = fields.command.trim();
  if (command === '') return { ok: false, errorKey: 'loop.ui.create.commandMissing' };
  const folder = normalizeCheckFolder(fields.folder);
  if (folder === null) return { ok: false, errorKey: 'loop.ui.create.folderInvalid' };
  const used = new Set(form.criteria.map((c) => c.id));
  let seq = form.criteria.length + 1;
  while (used.has(`cmd-${seq}`)) seq += 1;
  const text = fields.description.trim() || command;
  const next: DraftCriterion = {
    id: `cmd-${seq}`,
    enabled: true,
    text,
    check: { kind: 'command', name: text, command, cwd: folder === '' ? null : folder },
    level: /test|spec|e2e|pytest/i.test(command) ? 'L2' : 'L1',
    custom: true,
  };
  return { ok: true, form: { ...form, criteria: [...form.criteria, next] } };
}

/** Toggles whether a draft criterion is included in the loop. */
export function toggleDraftCriterion(form: LoopDraftForm, id: string): LoopDraftForm {
  return {
    ...form,
    criteria: form.criteria.map((c) => (c.id === id ? { ...c, enabled: !c.enabled } : c)),
  };
}

/** Edits a draft criterion's human-readable text. */
export function editDraftCriterionText(form: LoopDraftForm, id: string, text: string): LoopDraftForm {
  return {
    ...form,
    criteria: form.criteria.map((c) => (c.id === id ? { ...c, text } : c)),
  };
}

/** Removes a custom draft criterion from the form. */
export function removeDraftCriterion(form: LoopDraftForm, id: string): LoopDraftForm {
  return {
    ...form,
    criteria: form.criteria.filter((c) => c.id !== id),
  };
}

/** Whether a criterion satisfies the contract's requirement of at least one `command` or `verifyConfig` check. */
export function isExecutableCriterion(criterion: Pick<DraftCriterion, 'enabled' | 'check'>): boolean {
  return criterion.enabled && (criterion.check.kind === 'command' || criterion.check.kind === 'verifyConfig');
}

/** Validates the create-sheet form and builds the `loopStart` request payload. */
export function buildLoopStartArgs(
  paneId: string,
  form: LoopDraftForm,
): { ok: true; args: LoopStartArgs } | { ok: false; errorKey: string } {
  const goal = form.goal.trim();
  if (goal.length === 0) return { ok: false, errorKey: 'loop.ui.create.goalRequired' };

  const enabled = form.criteria.filter((c) => c.enabled);
  if (!enabled.some(isExecutableCriterion)) {
    return { ok: false, errorKey: 'loop.ui.create.commandRequired' };
  }

  // The host's ranges (mighty-delegation Limits::checked): 1–50 iterations, 1–1440 minutes, 0.1–500 USD.
  const read = (text: string) => (text.trim() === '' ? NaN : Number(text.trim()));
  const maxIterations = read(form.maxIterations);
  const maxMinutes = read(form.maxMinutes);
  const maxCostUsd = read(form.maxCostUsd);
  if (!Number.isInteger(maxIterations) || maxIterations < LOOP_LIMITS.iterations[0] || maxIterations > LOOP_LIMITS.iterations[1]) {
    return { ok: false, errorKey: 'loop.ui.create.limitsInvalid' };
  }
  if (!Number.isInteger(maxMinutes) || maxMinutes < LOOP_LIMITS.minutes[0] || maxMinutes > LOOP_LIMITS.minutes[1]) {
    return { ok: false, errorKey: 'loop.ui.create.limitsInvalid' };
  }
  if (!Number.isFinite(maxCostUsd) || maxCostUsd < LOOP_LIMITS.costUsd[0] || maxCostUsd > LOOP_LIMITS.costUsd[1]) {
    return { ok: false, errorKey: 'loop.ui.create.limitsInvalid' };
  }

  const criteria: Criterion[] = enabled.map((c) => ({
    id: c.id,
    text: c.text.trim() || c.check.name || c.id,
    check: c.check,
    level: c.level,
    status: 'pending',
    evidence: null,
  }));

  return {
    ok: true,
    args: {
      paneId,
      goal,
      criteria,
      limits: { maxIterations, maxMinutes, maxCostUsd },
    },
  };
}

/** MC-135: `loopStart`'s arguments for a workspace: the form checked as [`buildLoopStartArgs`] checks it, then the workspace and the
 *  loop bot's agent and model in the pane's place. */
export function buildWorkspaceLoopStartArgs(
  target: { workspaceId: string; agent: string; model: string },
  form: LoopDraftForm,
  after: LoopAfter = defaultAfter,
  usageLimitFallback?: string | null,
  freshContext = false,
  usePoints = true,
): { ok: true; args: WorkspaceLoopStartArgs } | { ok: false; errorKey: string } {
  if (target.workspaceId.trim() === '') return { ok: false, errorKey: 'loop.ui.create.workspaceRequired' };
  const built = buildLoopStartArgs('', form);
  if (!built.ok) return built;
  const { paneId: _pane, ...rest } = built.args;
  const model = target.model.trim();
  const improve = after.rounds > 0 && after.lenses.length > 0 ? { lenses: after.lenses, rounds: after.rounds } : null;
  const fallback =
    usageLimitFallback && usageLimitFallback.trim() !== '' && usageLimitFallback.trim() !== 'off'
      ? usageLimitFallback.trim()
      : undefined;
  const rubric = after.judge !== 'off' ? (after.rubric ?? '').trim() : '';
  return {
    ok: true,
    args: {
      ...rest,
      workspaceId: target.workspaceId,
      agent: target.agent || 'claude',
      ...(model ? { model } : {}),
      improve,
      judge: after.judge,
      ...(after.propose && after.propose !== 'off' ? { propose: after.propose } : {}),
      ...(rubric ? { rubric } : {}),
      ...(freshContext ? { freshContext: true } : {}),
      ...(usePoints ? {} : { usePoints: false as const }),
      ...(fallback ? { usageLimitFallback: fallback } : {}),
    },
  };
}

/** MC-467: words that name a release in a project's task (`.mighty.yaml`, package scripts, Makefile, justfile …). */
// The Korean words are allowed literals (scripts/korean-literal-budget.json): a project's own task names, matched, not shown.
const RELEASE_WORDS = ['releas', 'deploy', 'publish', 'ship', '배포', '릴리스', '릴리즈', 'リリース', 'デプロイ', '发布', '部署'];
const RELEASE_TASK = new RegExp(RELEASE_WORDS.join('|'), 'i');

/** MC-467: whether a project's tasks hold one that releases, so 메인 프로젝트 작업 실행 has something to run after a merge. */
export function hasReleaseTask(tasks: readonly { id: string; name: string; description?: string | null }[]): boolean {
  return tasks.some((task) => RELEASE_TASK.test(`${task.id} ${task.name} ${task.description ?? ''}`));
}
