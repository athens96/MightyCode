// MC-158: pure rules and defensive wire parsers for the phone's loops list, detail, live progress, time warnings, and turns.
// Mirrors native/windows/web/src/loops/model.ts and rounds.ts.
import type {
  CriterionStatus,
  ImprovementOutcome,
  IterationOutcome,
  LoopState,
  LoopVerdict,
  MobileLoop,
  MobileLoopAgentNote,
  MobileLoopCheckProgress,
  MobileLoopCriterion,
  MobileLoopCriterionCheck,
  MobileLoopDraft,
  MobileLoopGuard,
  MobileLoopImprovement,
  MobileLoopIteration,
  MobileLoopJudgement,
  MobileLoopLimitRun,
  MobileLoopLimits,
  MobileLoopPointFact,
  MobileLoopProgress,
  MobileLoopProposal,
  MobileLoopProposalAsk,
  MobileLoopProposalSource,
  MobileLoopProposals,
  MobileLoopRound,
  MobileLoopRoundCheck,
  MobileLoopRoundFile,
  MobileLoopRoundHelper,
  MobileLoopRoundSaid,
  MobileLoopRoundStep,
  MobileLoopRounds,
  MobileLoopStartPayload,
  MobileLoopUsedPoint,
  MobileLoopMergeStep,
  MobileLoops,
  MobileNextLoopPoint,
} from '@/api/types';
import type { Tone } from '@/lib/status-tone';

export type LoopGroup = 'waiting' | 'running' | 'finished' | 'completed';
export const LOOP_GROUPS: readonly LoopGroup[] = ['waiting', 'running', 'finished', 'completed'];

export const LOOP_GROUP_KEYS: Record<LoopGroup, string> = {
  waiting: 'loop.ui.group.waiting',
  running: 'loop.ui.group.running',
  finished: 'loop.ui.group.finished',
  completed: 'loop.ui.group.completed',
};

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

const STOP_KEYS: Readonly<Record<string, string>> = {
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

const PAUSE_KEYS: Readonly<Record<string, string>> = {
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

const GUARD_KEYS: Readonly<Record<string, string>> = {
  testsRemoved: 'loop.ui.guard.testsRemoved',
  skipAdded: 'loop.ui.guard.skipAdded',
  protectedChanged: 'loop.ui.guard.protectedChanged',
  noNewTest: 'loop.ui.guard.noNewTest',
  branchChanged: 'loop.ui.guard.branchChanged',
};

const PHASE_KEYS: Readonly<Record<string, string>> = {
  prepare: 'loop.ui.phase.prepare',
  build: 'loop.ui.phase.build',
  verify: 'loop.ui.phase.verify',
  repair: 'loop.ui.phase.repair',
  judge: 'loop.ui.phase.judge',
  improve: 'loop.ui.phase.improve',
  done: 'loop.ui.phase.done',
};

const LENS_KEYS: Readonly<Record<string, string>> = {
  security: 'loop.ui.lens.security',
  correctness: 'loop.ui.lens.correctness',
  performance: 'loop.ui.lens.performance',
  ux: 'loop.ui.lens.ux',
};

const IMPROVE_END_KEYS: Readonly<Record<string, string>> = {
  rounds: 'loop.ui.improve.end.rounds',
  nothingKept: 'loop.ui.improve.end.nothingKept',
  maxMinutes: 'loop.ui.improve.end.maxMinutes',
  budget: 'loop.ui.improve.end.budget',
  turnEnded: 'loop.ui.improve.end.turnEnded',
  noSnapshot: 'loop.ui.improve.end.noSnapshot',
};

const STAGE_KEYS: Readonly<Record<LoopStage, string>> = {
  prepare: 'loop.ui.stage.prepare',
  baseline: 'loop.ui.stage.baseline',
  work: 'loop.ui.stage.work',
  check: 'loop.ui.stage.check',
  judge: 'loop.ui.stage.judge',
  improve: 'loop.ui.stage.improve',
};

const CHECK_STATE_KEYS: Readonly<Record<string, string>> = {
  waiting: 'loop.ui.progress.state.waiting',
  running: 'loop.ui.progress.state.running',
  passed: 'loop.ui.progress.state.passed',
  failed: 'loop.ui.progress.state.failed',
};

const USE_KIND_KEYS: Readonly<Record<string, string>> = {
  read: 'loop.ui.round.use.read',
  edit: 'loop.ui.round.use.edit',
  command: 'loop.ui.round.use.command',
  tool: 'loop.ui.round.use.tool',
};

const JUDGE_NAMES: Readonly<Record<string, string>> = {
  claude: 'Claude',
  codex: 'Codex',
  gemini: 'Gemini',
  pi: 'Pi',
};

export type LoopStage = 'prepare' | 'baseline' | 'work' | 'check' | 'judge' | 'improve';

const STAGE_OF_STEP: Readonly<Record<string, LoopStage>> = {
  prepare: 'prepare',
  baseline: 'baseline',
  build: 'work',
  repair: 'work',
  improve: 'improve',
  check: 'check',
  recheck: 'check',
  judge: 'judge',
};

export function isFinished(loop: Pick<MobileLoop, 'state'>): boolean {
  return loop.state === 'passed' || loop.state === 'failed' || loop.state === 'stopped';
}

export function hasGuardFlags(loop: Pick<MobileLoop, 'guard'>): boolean {
  return (loop.guard?.flags?.length ?? 0) > 0;
}

export function loopGroup(loop: Pick<MobileLoop, 'state' | 'completedAt'>): LoopGroup | null {
  if (loop.state === 'draft') return null;
  // MC-249 parity: completed by the person (루프 완료): kept apart until deleted on the desktop.
  if (loop.completedAt && isFinished(loop)) return 'completed';
  if (isFinished(loop)) return 'finished';
  if (loop.state === 'paused') return 'waiting';
  return 'running';
}

export function groupLoops(loops: readonly MobileLoop[]): { group: LoopGroup; loops: MobileLoop[] }[] {
  return LOOP_GROUPS.map((group) => ({
    group,
    loops: loops.filter((loop) => loopGroup(loop) === group),
  })).filter((entry) => entry.loops.length > 0);
}

/** Paused loops needing the person's decision on one host. */
export function waitingLoopCount(data: MobileLoops | undefined): number {
  if (!data) return 0;
  return data.loops.filter((loop) => loop.state === 'paused').length;
}

/** Running or paused loops on one host. */
export function activeLoopCount(data: MobileLoops | undefined): number {
  if (!data) return 0;
  return data.loops.filter((loop) => loop.state === 'running' || loop.state === 'paused').length;
}

/** Maximum characters accepted for a non-interrupting status note (matches desktop & mighty-delegation). */
export const MAXIMUM_AGENT_NOTE_CHARS = 500;

/** The active loop (running or paused) driving a pane, derived from the host's loops list. */
export function activeLoopForPane(loops: readonly MobileLoop[] | undefined, paneId: string): MobileLoop | undefined {
  if (!loops || !paneId) return undefined;
  return loops.find((loop) => loop.paneId === paneId && (loop.state === 'running' || loop.state === 'paused'));
}

/** Whether a loop matches a search query (title, goal, bot, workspace, stopReason, criteria). */
export function loopMatches(loop: MobileLoop, search: string): boolean {
  const words = search.trim().toLowerCase();
  if (words.length === 0) return true;
  const hay = [
    loop.title,
    loop.goal,
    loop.bot ?? '',
    loop.workspace ?? '',
    loop.stopReason ?? '',
    ...loop.criteria.flatMap((c) => [c.text, c.check.name ?? '', c.check.command ?? '']),
  ];
  return hay.some((part) => part.toLowerCase().includes(words));
}

/** Clamped 0–1 ratio for progress bars. */
export function meterFraction(used: number, max: number): number {
  if (!(max > 0) || !Number.isFinite(used)) return 0;
  return Math.max(0, Math.min(1, used / max));
}

/** First failing criterion of a loop, if any. */
export function firstFailingCriterion(loop: Pick<MobileLoop, 'criteria'>): MobileLoopCriterion | undefined {
  return loop.criteria.find((criterion) => criterion.status === 'failed');
}

/** MC-208 parity: a loop stopped by the user or whose turn ended badly can continue while its pane is open. MC-456: so can one that
 *  used all its rounds (다시 돌리기). */
export function loopContinues(loop: Pick<MobileLoop, 'state' | 'stopReason' | 'completedAt'>, paneOpen: boolean): boolean {
  // MC-249 parity: a completed loop only waits to be deleted; it never runs again.
  return paneOpen && !loop.completedAt && (loop.state === 'stopped' || loop.state === 'failed')
    && (loop.stopReason === 'person' || loop.stopReason === 'repairEnded' || loop.stopReason === 'maxIterations');
}

/** MC-191 parity: whether a finished loop's bot may hold unmerged work that can be discarded. */
export function offersDiscard(
  loop: Pick<MobileLoop, 'bot' | 'state' | 'mergedCommit' | 'iterations' | 'improvements' | 'limitRuns'>,
  paneOpen: boolean,
): boolean {
  return (
    Boolean(loop.bot) &&
    paneOpen &&
    isFinished(loop) &&
    !loop.mergedCommit &&
    [...loop.iterations, ...(loop.improvements ?? []), ...(loop.limitRuns ?? [])].some((turn) => turn.changedFiles > 0)
  );
}

export type FinishStepState = 'done' | 'now' | 'later';

/** Computes mutually exclusive 3-step finish bar states so exactly one step is active (`now`) at a time. */
export function finishStepStates(
  open: boolean,
  hasHandoff: boolean,
  handoffVisited: boolean,
): { merge: FinishStepState; release: FinishStepState | null; close: FinishStepState } {
  if (open) {
    return { merge: 'now', release: hasHandoff ? 'later' : null, close: 'later' };
  }
  if (!hasHandoff) {
    return { merge: 'done', release: null, close: 'now' };
  }
  if (!handoffVisited) {
    return { merge: 'done', release: 'now', close: 'later' };
  }
  return { merge: 'done', release: 'done', close: 'now' };
}

// ── Create form rules (parity with desktop LoopCreateSheet) ──────────────────

export const LOOP_LIMITS = { iterations: [1, 50], minutes: [1, 24 * 60], costUsd: [0.1, 500] } as const;
export const LOOP_LENSES = ['security', 'correctness', 'performance', 'ux'] as const;
export type LoopLens = (typeof LOOP_LENSES)[number];
export const MAXIMUM_IMPROVE_ROUNDS = 3;
export const LOOP_JUDGES: readonly { id: string; label: string }[] = [
  { id: 'claude', label: 'Claude' },
  { id: 'codex', label: 'Codex' },
  { id: 'gemini', label: 'Gemini' },
  { id: 'pi', label: 'Pi' },
];

export interface LoopAfter {
  lenses: LoopLens[];
  rounds: number;
  judge: string;
  /** MC-573: whether better ways are looked for and proposed: each asked about, all accepted, or none. */
  propose?: 'ask' | 'auto' | 'off';
  /** The person's rubric for the judge; sent only with a judge. */
  rubric?: string;
}

/** The longest rubric the host takes (loops.rs RUBRIC_CHARS), and the longest line of a point (loop_points.rs POINT_CHARS). */
export const LOOP_RUBRIC_CHARS = 6_000;
export const LOOP_POINT_CHARS = 400;

export const DEFAULT_AFTER: LoopAfter = { lenses: [...LOOP_LENSES], rounds: 1, judge: 'auto', propose: 'ask' };

export const DEFAULT_LIMITS: MobileLoopLimits = { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 };

export interface DraftCriterion {
  id: string;
  enabled: boolean;
  text: string;
  check: MobileLoopCriterionCheck;
  level: string;
  custom?: boolean;
}

export interface LoopDraftForm {
  goal: string;
  criteria: DraftCriterion[];
  maxIterations: string;
  maxMinutes: string;
  maxCostUsd: string;
}

export function toggleLens(after: LoopAfter, lens: LoopLens): LoopAfter {
  const on = after.lenses.includes(lens);
  return { ...after, lenses: LOOP_LENSES.filter((l) => (l === lens ? !on : after.lenses.includes(l))) };
}

export function formFromDraft(draft: Partial<MobileLoopDraft> | null | undefined, initialGoal: string): LoopDraftForm {
  const limits = draft?.limits ?? DEFAULT_LIMITS;
  const proposals = draft?.criteria ?? [];
  const hasTests = proposals.some((c) => c.level !== 'L1');
  const criteria: DraftCriterion[] = proposals.map((c, index) => ({
    id: c.id || `c${index + 1}`,
    enabled: !(hasTests && c.check.kind === 'command' && c.level === 'L1'),
    text: c.text || c.check.name || c.id || `c${index + 1}`,
    check: { ...c.check },
    level: c.level || 'L2',
  }));
  const goal = initialGoal.trim().length > 0 ? initialGoal : (draft?.goal ?? '');
  return {
    goal,
    criteria,
    maxIterations: String(limits.maxIterations ?? DEFAULT_LIMITS.maxIterations),
    maxMinutes: String(limits.maxMinutes ?? DEFAULT_LIMITS.maxMinutes),
    maxCostUsd: String(limits.maxCostUsd ?? DEFAULT_LIMITS.maxCostUsd),
  };
}

export function normalizeCheckFolder(raw: string): string | null {
  if (/[\u0000-\u001F\u007F]/.test(raw)) return null;
  const folder = raw.trim().replace(/\\/g, '/').replace(/^\.\//, '').replace(/\/+$/, '');
  if (folder === '' || folder === '.') return '';
  if (folder.startsWith('/') || /^[A-Za-z]:/.test(folder) || folder.split('/').includes('..')) return null;
  return folder;
}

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
  const label = fields.description.trim() || command;
  const next: DraftCriterion = {
    id: `cmd-${seq}`,
    enabled: true,
    text: label,
    check: { kind: 'command', name: label, command, cwd: folder === '' ? null : folder },
    level: /test|spec|e2e|pytest/i.test(command) ? 'L2' : 'L1',
    custom: true,
  };
  return { ok: true, form: { ...form, criteria: [...form.criteria, next] } };
}

export function toggleDraftCriterion(form: LoopDraftForm, id: string): LoopDraftForm {
  return {
    ...form,
    criteria: form.criteria.map((c) => (c.id === id ? { ...c, enabled: !c.enabled } : c)),
  };
}

export function editDraftCriterionText(form: LoopDraftForm, id: string, nextText: string): LoopDraftForm {
  return {
    ...form,
    criteria: form.criteria.map((c) => (c.id === id ? { ...c, text: nextText } : c)),
  };
}

export function removeDraftCriterion(form: LoopDraftForm, id: string): LoopDraftForm {
  return {
    ...form,
    criteria: form.criteria.filter((c) => c.id !== id),
  };
}

export function buildMobileLoopStartPayload(
  target: { workspaceId: string; agent: string; model?: string },
  form: LoopDraftForm,
  after: LoopAfter = DEFAULT_AFTER,
  usePoints = true,
): { ok: true; payload: MobileLoopStartPayload } | { ok: false; errorKey: string } {
  const workspaceId = target.workspaceId.trim();
  if (workspaceId === '') return { ok: false, errorKey: 'loop.ui.create.workspaceRequired' };
  const goal = form.goal.trim();
  if (goal.length === 0) return { ok: false, errorKey: 'loop.ui.create.goalRequired' };
  const enabled = form.criteria.filter((c) => c.enabled);
  const hasExecutable = enabled.some((c) => c.check.kind === 'command' || c.check.kind === 'verifyConfig');
  if (!hasExecutable) return { ok: false, errorKey: 'loop.ui.create.commandRequired' };

  const read = (raw: string) => (raw.trim() === '' ? NaN : Number(raw.trim()));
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

  const criteria: MobileLoopCriterion[] = enabled.map((c) => ({
    id: c.id,
    text: c.text.trim() || c.check.name || c.id,
    check: c.check,
    level: c.level,
    status: 'pending',
    evidence: null,
  }));
  const model = target.model?.trim();
  const improve = after.rounds > 0 && after.lenses.length > 0 ? { lenses: [...after.lenses], rounds: after.rounds } : null;
  const rubric = after.judge === 'off' ? '' : (after.rubric ?? '').trim();

  return {
    ok: true,
    payload: {
      workspaceId,
      agent: target.agent.trim() || 'claude',
      ...(model ? { model } : {}),
      goal,
      criteria,
      limits: { maxIterations, maxMinutes, maxCostUsd },
      improve,
      judge: after.judge === 'off' ? null : after.judge,
      ...(after.propose && after.propose !== 'off' ? { propose: after.propose } : {}),
      ...(rubric ? { rubric } : {}),
      ...(usePoints ? {} : { usePoints: false as const }),
    },
  };
}

export function iterationProgress(loop: Pick<MobileLoop, 'iterations' | 'limits'>): { current: number; max: number } {
  const current = loop.iterations.reduce((highest, item) => Math.max(highest, item.n), loop.iterations.length);
  return { current, max: Math.max(1, loop.limits.maxIterations) };
}

export function formatUsd(amount: number): string {
  const safe = Number.isFinite(amount) && amount >= 0 ? amount : 0;
  return `$${safe.toFixed(2)}`;
}

export function elapsedMinutes(startedAt?: string | null, finishedAt?: string | null, now = Date.now()): number {
  if (!startedAt) return 0;
  const start = Date.parse(startedAt);
  if (Number.isNaN(start)) return 0;
  const end = finishedAt ? Date.parse(finishedAt) : now;
  if (Number.isNaN(end)) return 0;
  return Math.max(0, Math.floor((end - start) / 60_000));
}

/** Whole active minutes the loop was driven (paused time excluded). */
export function drivenMinutes(
  loop: Pick<MobileLoop, 'state' | 'startedAt' | 'finishedAt' | 'activeMinutes' | 'activeAt'>,
  now = Date.now(),
): number {
  if (loop.activeMinutes === undefined) return elapsedMinutes(loop.startedAt, loop.finishedAt, now);
  const counted = loop.activeAt ? Date.parse(loop.activeAt) : NaN;
  const since = loop.state === 'running' && !Number.isNaN(counted) ? Math.max(0, now - counted) / 60_000 : 0;
  return Math.max(0, Math.floor(loop.activeMinutes + since));
}

/** True when an unfinished loop has run past its warning time (`maxMinutes`). */
export function ranLong(
  loop: Pick<MobileLoop, 'state' | 'startedAt' | 'finishedAt' | 'activeMinutes' | 'activeAt' | 'limits'>,
  now = Date.now(),
): boolean {
  return (
    (loop.state === 'running' || loop.state === 'paused') &&
    loop.limits.maxMinutes > 0 &&
    drivenMinutes(loop, now) >= loop.limits.maxMinutes
  );
}

export function formatMinutes(minutes: number, t: Translate): string {
  const safe = Math.max(0, Math.floor(minutes));
  if (safe < 60) return t('loop.ui.duration.minutes', { n: safe });
  const hours = Math.floor(safe / 60);
  const rem = safe % 60;
  if (rem === 0) return t('loop.ui.duration.hours', { n: hours });
  return t('loop.ui.duration.hoursMinutes', { h: hours, m: rem });
}

export function formatDurationMs(durationMs: number | null | undefined): string | null {
  if (typeof durationMs !== 'number' || !Number.isFinite(durationMs) || durationMs < 0) return null;
  if (durationMs < 10_000) return `${(Math.round(durationMs / 100) / 10).toFixed(1)}s`;
  const secs = Math.round(durationMs / 1000);
  if (secs < 60) return `${secs}s`;
  return `${Math.floor(secs / 60)}m ${String(secs % 60).padStart(2, '0')}s`;
}

export function formatElapsed(ms: number, t: Translate): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  if (seconds < 60) return t('loop.ui.progress.seconds', { n: seconds });
  if (seconds < 3600) return t('loop.ui.progress.minutesSeconds', { m: Math.floor(seconds / 60), s: seconds % 60 });
  return formatMinutes(Math.floor(seconds / 60), t);
}

export function sinceMs(since: string | undefined, now: number): number | null {
  const start = since ? Date.parse(since) : NaN;
  return Number.isNaN(start) ? null : Math.max(0, now - start);
}

export function stopReasonWords(reason: string | null | undefined, t: Translate): string {
  if (!reason) return '';
  const key = Object.hasOwn(STOP_KEYS, reason) ? STOP_KEYS[reason] : undefined;
  return key ? t(key) : reason;
}

export function pauseReasonWords(
  loop: Pick<MobileLoop, 'state' | 'pauseReason'> & Partial<Pick<MobileLoop, 'limitResetsAt'>>,
  t: Translate,
): string {
  if (loop.state !== 'paused' || !loop.pauseReason) return '';
  if (loop.pauseReason === 'usageLimit' && loop.limitResetsAt && loop.limitResetsAt.trim() !== '') {
    return t('loop.ui.pause.usageLimitWithReset', { reset: loop.limitResetsAt.trim() });
  }
  const key = Object.hasOwn(PAUSE_KEYS, loop.pauseReason) ? PAUSE_KEYS[loop.pauseReason] : undefined;
  return key ? t(key) : loop.pauseReason;
}

export function guardFlagWords(flag: string, t: Translate): string {
  const key = Object.hasOwn(GUARD_KEYS, flag) ? GUARD_KEYS[flag] : undefined;
  return key ? t(key) : flag;
}

export function phaseWords(phase: string | null | undefined, t: Translate): string {
  if (!phase) return '';
  const key = Object.hasOwn(PHASE_KEYS, phase) ? PHASE_KEYS[phase] : undefined;
  return key ? t(key) : phase;
}

export function lensWords(lens: string, t: Translate): string {
  const key = Object.hasOwn(LENS_KEYS, lens) ? LENS_KEYS[lens] : undefined;
  return key ? t(key) : lens;
}

/** MC-573: an improvement's name: the accepted proposal it carries out, else the point of view it looked from. */
export function improvementName(
  loop: Pick<MobileLoop, 'proposals'>,
  improvement: Pick<MobileLoopImprovement, 'lens' | 'proposal'>,
  t: Translate,
): string {
  const proposal = improvement.proposal ? loop.proposals?.items.find((p) => p.id === improvement.proposal) : undefined;
  return proposal ? sanitizeDisplayText(proposal.title) : lensWords(improvement.lens, t);
}

/** An improvement's own key: a round may carry out several proposals from the same point of view. */
export function improvementKey(improvement: Pick<MobileLoopImprovement, 'round' | 'lens' | 'proposal'>): string {
  return `m${improvement.round}-${improvement.lens}${improvement.proposal ? `-${improvement.proposal}` : ''}`;
}

/** MC-573: the proposals that wait for the person's word now. */
export function waitingProposals(loop: Pick<MobileLoop, 'state' | 'pauseReason' | 'proposals'>): MobileLoopProposal[] {
  if (loop.state !== 'paused' || loop.pauseReason !== 'proposal') return [];
  return (loop.proposals?.items ?? []).filter((p) => p.status === 'waiting');
}

/** MC-526: one fact behind a point, in the person's words. */
export function pointFactWords(fact: MobileLoopPointFact, t: Translate): string {
  const words = sanitizeDisplayText(fact.text);
  if (fact.kind === 'judge') return t('loop.ui.point.fact.judge', { n: fact.n, reason: words });
  if (fact.kind === 'improvement') return t('loop.ui.point.fact.improvement', { n: fact.n, lens: lensWords(words, t) });
  const failed = t('loop.ui.point.fact.criterion', { n: fact.n, title: words || (fact.criterion ?? '') });
  return fact.times > 1 ? `${failed} (${t('loop.ui.point.fact.times', { count: fact.times })})` : failed;
}

/** MC-573: how a proposal was answered. */
export function proposalChip(proposal: Pick<MobileLoopProposal, 'status' | 'auto'>, t: Translate): { label: string; tone: Tone } {
  switch (proposal.status) {
    case 'waiting':
      return { label: t('loop.ui.propose.chip.waiting'), tone: 'wait' };
    case 'accepted':
      return { label: t(proposal.auto ? 'loop.ui.propose.chip.auto' : 'loop.ui.propose.chip.accepted'), tone: 'done' };
    case 'declined':
      return { label: t('loop.ui.propose.chip.declined'), tone: 'stop' };
    default:
      return { label: proposal.status, tone: 'stop' };
  }
}

/** MC-573: when a look for proposals came: before the work, or in a round of improvement. */
export function proposalStageWords(at: Pick<MobileLoopProposal, 'stage' | 'round'>, t: Translate): string {
  return at.stage === 'improve' ? t('loop.ui.propose.stage.improve', { n: at.round }) : t('loop.ui.propose.stage.direction');
}

export function improveEndWords(end: string | null | undefined, t: Translate): string {
  if (!end) return '';
  const key = Object.hasOwn(IMPROVE_END_KEYS, end) ? IMPROVE_END_KEYS[end] : undefined;
  return key ? t(key) : end;
}

export function stageLabel(stage: LoopStage, t: Translate): string {
  return t(STAGE_KEYS[stage]);
}

export function checkProgressStateLabel(state: string, t: Translate): string {
  const key = Object.hasOwn(CHECK_STATE_KEYS, state) ? CHECK_STATE_KEYS[state] : undefined;
  return key ? t(key) : state;
}

export function useKindLabel(kind: string, t: Translate): string {
  const key = Object.hasOwn(USE_KIND_KEYS, kind) ? USE_KIND_KEYS[kind] : undefined;
  return t(key ?? 'loop.ui.round.use.tool');
}

export function judgeName(agent: string | null | undefined): string {
  if (!agent) return '';
  return (Object.hasOwn(JUDGE_NAMES, agent) ? JUDGE_NAMES[agent] : undefined) ?? agent;
}

/** Strips ASCII/C1 control characters (preserving tabs/newlines) and Unicode bidirectional override/isolate chars. */
const DISPLAY_CONTROL_BIDI_RE = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F\u202A-\u202E\u2066-\u2069\u200E\u200F\u061C]/g;

export function sanitizeDisplayText(value: string): string {
  return value.replace(DISPLAY_CONTROL_BIDI_RE, '');
}

/** Counts queued (undelivered) peer agent status notes on an active loop for list-row badges. */
export function unreadAgentNotesCount(loop: Pick<MobileLoop, 'state' | 'agentNotes'>): number {
  if (isFinished(loop) || !loop.agentNotes || loop.agentNotes.length === 0) return 0;
  return loop.agentNotes.reduce((sum, note) => sum + (note.delivered ? 0 : 1), 0);
}

// The phone has no fallback switch, so a loop paused at its usage limit only says to wait (MC-245); the desktop's
// `loop.ui.pause.guide.usageLimit` names a switch "below" that this screen never draws.
const PAUSE_GUIDE_KEYS: Readonly<Record<string, string>> = {
  usageLimit: 'loop.ui.pause.guide.usageLimitWait',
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

export function pauseGuideKey(loop: Pick<MobileLoop, 'pauseReason'>): string {
  const reason = loop.pauseReason ?? '';
  return Object.hasOwn(PAUSE_GUIDE_KEYS, reason) ? PAUSE_GUIDE_KEYS[reason]! : 'loop.ui.pause.guide.manual';
}

export function isNewTestAdded(loop: Pick<MobileLoop, 'requireNewTest' | 'guard'>): boolean {
  return Boolean(loop.requireNewTest && loop.guard && !loop.guard.unavailable && loop.guard.testsNow > loop.guard.testsAtStart);
}

export function stateChip(loop: Pick<MobileLoop, 'state' | 'guard' | 'pausing'>, t: Translate): { label: string; tone: Tone } {
  if (loop.state === 'passed') return { label: t('loop.ui.state.passed'), tone: 'done' };
  if (loop.state === 'failed') return { label: t('loop.ui.state.failed'), tone: 'err' };
  if (loop.state === 'stopped') return { label: t('loop.ui.state.stopped'), tone: 'stop' };
  if (loop.state === 'paused') return { label: t('loop.ui.state.paused'), tone: 'wait' };
  if (loop.pausing) return { label: t('loop.ui.state.pausing'), tone: 'wait' };
  if (hasGuardFlags(loop)) return { label: t('loop.ui.state.guard'), tone: 'wait' };
  return { label: t('loop.ui.state.running'), tone: 'run' };
}

/** MC-248 parity: the merge step is under way (the bot resolves or repairs, the criteria are checked, or it is being merged). */
export function mergeStepActive(loop: Pick<MobileLoop, 'mergeStep'>): boolean {
  return Boolean(loop.mergeStep) && loop.mergeStep?.stage !== 'stuck';
}

/** MC-231 parity: row status chip distinguishes merge-waiting and merged bot loops from generic passed state. */
export function rowChip(
  loop: Pick<MobileLoop, 'state' | 'guard' | 'pausing' | 'bot' | 'mergedCommit' | 'iterations' | 'improvements' | 'limitRuns' | 'mergeStep'>,
  paneOpen: boolean,
  t: Translate,
): { label: string; tone: Tone } {
  const review = loopReview(loop, paneOpen);
  if (review === 'open' && mergeStepActive(loop)) return { label: t('loop.ui.merge.chip'), tone: 'run' };
  if (review === 'open') return { label: t('loop.ui.state.mergeWaiting'), tone: 'wait' };
  if (review === 'merged') return { label: t('loop.ui.state.merged'), tone: 'done' };
  return stateChip(loop, t);
}

export function verdictChip(judgement: Pick<MobileLoopJudgement, 'verdict'>, t: Translate): { label: string; tone: Tone } {
  switch (judgement.verdict) {
    case 'met':
      return { label: t('loop.ui.judge.met'), tone: 'done' };
    case 'notMet':
      return { label: t('loop.ui.judge.notMet'), tone: 'err' };
    case 'unavailable':
      return { label: t('loop.ui.judge.unavailable'), tone: 'wait' };
  }
}

export function improvementChip(improvement: Pick<MobileLoopImprovement, 'outcome'>, t: Translate): { label: string; tone: Tone } {
  switch (improvement.outcome) {
    case 'running':
      return { label: t('loop.ui.improve.outcome.running'), tone: 'run' };
    case 'kept':
      return { label: t('loop.ui.improve.outcome.kept'), tone: 'done' };
    case 'reverted':
      return { label: t('loop.ui.improve.outcome.reverted'), tone: 'wait' };
    case 'nothing':
      return { label: t('loop.ui.improve.outcome.nothing'), tone: 'stop' };
    case 'unfinished':
      return { label: t('loop.ui.improve.outcome.unfinished'), tone: 'wait' };
  }
}

export function criterionTitle(criterion: MobileLoopCriterion): string {
  return sanitizeDisplayText(criterion.text.trim() || criterion.check.name?.trim() || criterion.id);
}

export function criterionDetail(criterion: Pick<MobileLoopCriterion, 'check'>, t: Translate): string {
  const { kind, command, cwd, name } = criterion.check;
  if (kind === 'checklist') return '';
  const place = cwd && cwd.trim() !== '' ? cwd : t('loop.ui.create.workspaceTop');
  if (command && command.trim() !== '') return `${place} · ${command}`;
  return kind === 'verifyConfig' ? `${t('loop.ui.create.verifyConfig')} · ${name ?? ''}`.trim() : place;
}

export function failedCriterionLabel(idOrName: string, criteria: readonly MobileLoopCriterion[]): string {
  const match = criteria.find((c) => c.id === idOrName || c.check.name === idOrName);
  return sanitizeDisplayText(match ? match.text || match.check.name || idOrName : idOrName);
}

export function loopStages(loop: MobileLoop): { stage: LoopStage; at: 'done' | 'now' | 'later' }[] {
  const stages: LoopStage[] = [];
  if (loop.bot) stages.push('prepare');
  stages.push('baseline', 'work', 'check');
  if (loop.judge) stages.push('judge');
  if (loop.improve) stages.push('improve');
  const improving = (loop.improvements ?? []).some((i) => i.outcome === 'running');
  // MC-573: a look for proposals belongs to what it comes before: the work, or once there is some, its improving.
  const proposing: LoopStage | undefined =
    loop.progress?.step === 'propose' ? (loop.iterations.length > 0 ? 'improve' : 'work') : undefined;
  const now = loop.progress ? (improving ? 'improve' : (proposing ?? STAGE_OF_STEP[loop.progress.step])) : undefined;
  const index = now ? stages.indexOf(now) : -1;
  return stages.map((stage, i) => ({ stage, at: index < 0 || i > index ? 'later' : i === index ? 'now' : 'done' }));
}

export function progressWords(loop: MobileLoop, t: Translate): string {
  const progress = loop.progress;
  if (!progress || loop.state !== 'running') return '';
  const improving = (loop.improvements ?? []).find((i) => i.outcome === 'running');
  const checks = progress.checks ?? [];
  const done = checks.filter((c) => c.state === 'passed' || c.state === 'failed').length;
  switch (progress.step) {
    case 'prepare':
      return t('loop.ui.progress.prepare');
    case 'baseline':
      return `${t('loop.ui.progress.baseline')} ${done}/${checks.length}`;
    case 'build':
      return t('loop.ui.progress.build');
    case 'repair':
      return t('loop.ui.progress.repair', { n: iterationProgress(loop).current });
    case 'improve':
      return t('loop.ui.progress.improve', { lens: improving ? improvementName(loop, improving, t) : '' });
    case 'propose':
      return progress.agent ? t('loop.ui.progress.proposeBy', { agent: judgeName(progress.agent) }) : t('loop.ui.progress.propose');
    case 'check': {
      const words = t('loop.ui.progress.check', { done, total: checks.length });
      return improving ? `${improvementName(loop, improving, t)} · ${words}` : words;
    }
    case 'recheck':
      return t('loop.ui.progress.recheck');
    case 'judge':
      return progress.agent ? t('loop.ui.progress.judgeBy', { agent: judgeName(progress.agent) }) : t('loop.ui.progress.judge');
    default:
      return progress.step;
  }
}

export function whyProgressNow(loop: MobileLoop, t: Translate): string {
  const progress = loop.progress;
  if (!progress || loop.state !== 'running') return '';
  const improving = (loop.improvements ?? []).find((i) => i.outcome === 'running');
  switch (progress.step) {
    case 'prepare':
      return t('loop.ui.progress.why.prepare');
    case 'baseline':
      return t('loop.ui.progress.why.baseline');
    case 'build':
      return t('loop.ui.progress.why.build');
    case 'check':
      return t('loop.ui.progress.why.check');
    case 'recheck':
      return t('loop.ui.progress.why.recheck');
    case 'judge':
      return t('loop.ui.progress.why.judge');
    case 'propose':
      return t('loop.ui.progress.why.propose');
    case 'improve':
      return improving?.proposal
        ? t('loop.ui.round.why.proposal')
        : t('loop.ui.progress.why.improve', { lens: improving ? lensWords(improving.lens, t) : '' });
    case 'repair': {
      const prev = [...loop.iterations].reverse().find((it) => it.outcome !== 'running');
      if (prev && prev.failed.length > 0) {
        return t('loop.ui.round.why.failed', {
          names: prev.failed.map((id) => failedCriterionLabel(id, loop.criteria)).join(', '),
        });
      }
      const latestJudge = (loop.judgements ?? [])[(loop.judgements?.length ?? 0) - 1];
      if (latestJudge?.verdict === 'notMet') return t('loop.ui.round.why.judge');
      const flag = loop.guard?.flags?.[0];
      if (flag) return t('loop.ui.round.why.guard', { flag: guardFlagWords(flag, t) });
      return t('loop.ui.round.why.repair');
    }
    default:
      return '';
  }
}

export function progressLine(loop: MobileLoop, t: Translate, now: number): string {
  const words = progressWords(loop, t);
  if (!words) return '';
  const check = loop.progress?.checks?.find((c) => c.state === 'running');
  const name = check ? failedCriterionLabel(check.id, loop.criteria) : '';
  const ms = sinceMs(check?.startedAt ?? loop.progress?.since, now);
  const time = ms !== null && ms >= 60_000 ? t('loop.ui.progress.for', { time: formatMinutes(Math.floor(ms / 60_000), t) }) : '';
  return [words, name, time].filter(Boolean).join(' · ');
}

export function loopRowDetail(loop: MobileLoop, t: Translate, now = Date.now()): { iterations: string; detail: string; cost: string } {
  const { current, max } = iterationProgress(loop);
  const iterations = t('loop.ui.iterationRatio', { n: current, max });
  const cost = formatUsd(loop.costUsd);

  if (isFinished(loop)) {
    const reason = loop.stopReason && loop.stopReason !== 'passed' ? stopReasonWords(loop.stopReason, t) : '';
    const detail = reason ? `${iterations} · ${reason}` : `${iterations} · ${cost}`;
    return { iterations, detail, cost };
  }

  const doing = progressLine(loop, t, now);
  if (doing) return { iterations, detail: `${doing} · ${iterations}`, cost };

  if (hasGuardFlags(loop)) {
    return { iterations, detail: `${iterations} · ${guardFlagWords(loop.guard.flags[0]!, t)}`, cost };
  }

  if (loop.state === 'paused') {
    return { iterations, detail: `${iterations} · ${pauseReasonWords(loop, t) || t('loop.ui.row.pausedHint')}`, cost };
  }

  const failing = loop.criteria.find((c) => c.status === 'failed');
  if (failing) {
    return { iterations, detail: `${iterations} · ${t('loop.ui.row.failing', { name: criterionTitle(failing) })}`, cost };
  }

  const phase = phaseWords(loop.phase, t);
  return { iterations, detail: phase ? `${iterations} · ${phase}` : iterations, cost };
}

export type LoopReview = 'open' | 'merged' | 'closed';

export function loopReview(
  loop: Pick<MobileLoop, 'bot' | 'state' | 'mergedCommit' | 'iterations' | 'improvements' | 'limitRuns'>,
  paneOpen: boolean,
): LoopReview | null {
  if (!loop.bot || loop.state !== 'passed') return null;
  if (loop.mergedCommit) return 'merged';
  if (![...loop.iterations, ...(loop.improvements ?? []), ...(loop.limitRuns ?? [])].some((turn) => turn.changedFiles > 0)) return null;
  return paneOpen ? 'open' : 'closed';
}

// ── Turns & rounds ──────────────────────────────────────────────────────────

export type LoopTurn = {
  key: string;
  startedAt: string;
  runId: string | null;
  running: boolean;
  judgements: MobileLoopJudgement[];
} & ({ kind: 'iteration'; it: MobileLoopIteration } | { kind: 'improvement'; it: MobileLoopImprovement });

export function loopTurns(
  loop: Pick<MobileLoop, 'iterations' | 'improvements' | 'judgements'>,
): { turns: LoopTurn[]; loose: MobileLoopJudgement[] } {
  const turns: LoopTurn[] = [
    ...loop.iterations.map(
      (it): LoopTurn => ({
        kind: 'iteration',
        it,
        key: `i${it.n}`,
        startedAt: it.startedAt ?? '',
        runId: it.runId ?? null,
        running: it.outcome === 'running',
        judgements: [],
      }),
    ),
    ...(loop.improvements ?? []).map(
      (it): LoopTurn => ({
        kind: 'improvement',
        it,
        key: improvementKey(it),
        startedAt: it.startedAt,
        runId: it.runId ?? null,
        running: it.outcome === 'running',
        judgements: [],
      }),
    ),
  ];
  turns.sort((a, b) => (a.startedAt && b.startedAt ? Date.parse(a.startedAt) - Date.parse(b.startedAt) || 0 : 0));
  const loose: MobileLoopJudgement[] = [];
  for (const judgement of loop.judgements ?? []) {
    const at = Date.parse(judgement.at);
    const after = Number.isNaN(at) ? turns : turns.filter((turn) => !turn.startedAt || Date.parse(turn.startedAt) <= at);
    const turn = after[after.length - 1];
    if (turn) turn.judgements.unshift(judgement);
    else loose.unshift(judgement);
  }
  return { turns, loose };
}

export function turnLabel(
  turn: LoopTurn,
  loop: Pick<MobileLoop, 'proposals'>,
  t: Translate,
): { name: string; kind: string; chip: { label: string; tone: Tone } } {
  if (turn.kind === 'improvement') {
    const chip = improvementChip(turn.it, t);
    return { name: improvementName(loop, turn.it, t), kind: t('loop.ui.improve.round', { n: turn.it.round }), chip };
  }
  const kind =
    turn.it.kind === 'build'
      ? t('loop.ui.kind.build')
      : turn.it.kind === 'repair'
        ? t('loop.ui.kind.repair')
        : turn.it.kind;
  const rejected = turn.it.outcome !== 'running' && turn.judgements[0]?.verdict === 'notMet';
  if (rejected && (turn.it.outcome === 'passed' || (turn.it.outcome === 'failed' && turn.it.failed.length === 0))) {
    return {
      name: t('loop.ui.iterationNumber', { n: turn.it.n }),
      kind,
      chip: { label: t('loop.ui.round.judgedLacking'), tone: 'wait' },
    };
  }
  const outcomeChip = (): { label: string; tone: Tone } => {
    switch (turn.it.outcome) {
      case 'running':
        return { label: t('loop.ui.outcome.running'), tone: 'run' };
      case 'passed':
        return { label: t('loop.ui.outcome.passed'), tone: 'done' };
      case 'failed':
        return { label: t('loop.ui.outcome.failed'), tone: 'err' };
      case 'stopped':
        return { label: t('loop.ui.outcome.stopped'), tone: 'stop' };
    }
  };
  return { name: t('loop.ui.iterationNumber', { n: turn.it.n }), kind, chip: outcomeChip() };
}

export function whyTurn(loop: MobileLoop, turns: readonly LoopTurn[], index: number, t: Translate): string {
  const turn = turns[index];
  if (!turn) return '';
  if (turn.kind === 'improvement') return t(turn.it.proposal ? 'loop.ui.round.why.proposal' : 'loop.ui.round.why.improve');
  if (turn.it.kind === 'build') return t('loop.ui.round.why.goal');
  const before = turns.slice(0, index).reverse();
  const last = before.find((b) => b.kind === 'iteration');
  if (last?.kind === 'iteration' && last.it.failed.length > 0) {
    return t('loop.ui.round.why.failed', {
      names: last.it.failed.map((id) => failedCriterionLabel(id, loop.criteria)).join(', '),
    });
  }
  if (before[0]?.judgements[0]?.verdict === 'notMet') return t('loop.ui.round.why.judge');
  const flag = index === turns.length - 1 && turn.running ? loop.guard?.flags?.[0] : undefined;
  return flag ? t('loop.ui.round.why.guard', { flag: guardFlagWords(flag, t) }) : t('loop.ui.round.why.repair');
}

export function answerLine(answer: string): string {
  for (const raw of answer.split('\n')) {
    const line = raw.replace(/^[\s>#*\-+|]+/, '').replace(/[*_`]+/g, '').trim();
    if (/[\p{L}\p{N}]/u.test(line)) return line.length > 160 ? `${line.slice(0, 159)}…` : line;
  }
  return '';
}

export function planDone(round: MobileLoopRound | null | undefined): { done: number; all: number } {
  const plan = round?.plan ?? [];
  return { done: plan.filter((step) => step.status === 'completed').length, all: plan.length };
}

export function roundOf(answer: MobileLoopRounds | null, turn: LoopTurn): MobileLoopRound | null {
  if (turn.runId && answer?.rounds[turn.runId]) return answer.rounds[turn.runId]!;
  return turn.running && !turn.runId ? (answer?.live ?? null) : null;
}

interface NetFile {
  status: string;
  oldPath?: string;
  added?: number;
  removed?: number;
}

function sumOptional(a: number | undefined, b: number | undefined): number | undefined {
  if (a === undefined && b === undefined) return undefined;
  return (a ?? 0) + (b ?? 0);
}

/**
 * What the kept turns changed, each file counted once (MC-245): the same net rules as the desktop report's
 * `aggregateChangedFiles` (added then deleted is no change, a rename keeps its first path), so both screens give one
 * number for one loop. Without the rounds' file lists it falls back to adding up the turns' own counts.
 */
export function netChangedFiles(
  turns: readonly LoopTurn[],
  rounds: MobileLoopRounds | null,
): { files: number; added: number; removed: number } {
  const kept = turns.filter((turn) => turn.kind === 'iteration' || turn.it.outcome === 'kept');
  const byPath = new Map<string, NetFile>();
  let extraUnlisted = 0;
  let sawRoundFiles = false;

  for (const turn of kept) {
    const round = roundOf(rounds, turn);
    if (!round || (round.files.length === 0 && round.more === 0)) continue;
    sawRoundFiles = true;
    extraUnlisted += Math.max(0, round.more);
    for (const file of round.files) {
      const earlier = (file.oldPath ? byPath.get(file.oldPath) : undefined) ?? byPath.get(file.path);
      if (file.oldPath) byPath.delete(file.oldPath);
      byPath.delete(file.path);
      if (earlier?.status === 'A' && file.status === 'D') continue;

      let status = file.status;
      if (earlier?.status === 'A') status = 'A';
      else if (earlier?.status === 'D' && file.status === 'A') status = 'M';
      else if (earlier?.status === 'R' && file.status === 'M') status = 'R';

      const oldPath = earlier?.status === 'A' ? undefined : (earlier?.oldPath ?? file.oldPath);
      const added = sumOptional(earlier?.added, file.added);
      const removed = sumOptional(earlier?.removed, file.removed);

      let path = file.path;
      let nextOldPath = oldPath;
      if (oldPath && status === 'D') {
        path = oldPath;
        nextOldPath = undefined;
      } else if (oldPath && oldPath === file.path) {
        if ((added ?? 0) + (removed ?? 0) === 0) continue;
        nextOldPath = undefined;
        status = 'M';
      }
      byPath.set(path, { status, oldPath: nextOldPath, added, removed });
    }
  }

  if (sawRoundFiles) {
    let added = 0;
    let removed = 0;
    for (const file of byPath.values()) {
      added += file.added ?? 0;
      removed += file.removed ?? 0;
    }
    return { files: byPath.size + extraUnlisted, added, removed };
  }
  return kept.reduce(
    (sum, turn) => ({
      files: sum.files + Math.max(0, turn.it.changedFiles),
      added: sum.added + Math.max(0, turn.it.added),
      removed: sum.removed + Math.max(0, turn.it.removed),
    }),
    { files: 0, added: 0, removed: 0 },
  );
}

export interface MobileFinalSummary {
  criteriaPassed: number;
  criteriaTotal: number;
  newTestAdded: boolean;
  newTestCount: number;
  keptImprovements: { key: string; lens: string; summary: string }[];
  totalImprovements: number;
  changedFiles: number;
  added: number;
  removed: number;
  conclusion: string | null;
  steps: { turn: LoopTurn; index: number; summary: string }[];
}

export function buildMobileFinalSummary(
  loop: MobileLoop,
  turns: readonly LoopTurn[],
  rounds: MobileLoopRounds | null,
): MobileFinalSummary {
  const criteriaPassed = loop.criteria.filter((c) => c.status === 'passed').length;
  const criteriaTotal = loop.criteria.length;
  const newTestCount = Math.max(0, (loop.guard?.testsNow ?? 0) - (loop.guard?.testsAtStart ?? 0));
  const newTestAdded = isNewTestAdded(loop);
  const keptImprovements: { key: string; lens: string; summary: string }[] = [];
  let conclusion: string | null = null;

  const steps: { turn: LoopTurn; index: number; summary: string }[] = [];
  for (let i = 0; i < turns.length; i += 1) {
    const turn = turns[i]!;
    const round = roundOf(rounds, turn);
    const line = answerLine(round?.answer ?? '');
    steps.push({ turn, index: i, summary: line });
    if (turn.kind === 'iteration' && round?.answer.trim()) {
      conclusion = round.answer.trim();
    }
    if (turn.kind === 'improvement' && turn.it.outcome === 'kept') {
      keptImprovements.push({ key: turn.key, lens: turn.it.lens, summary: line });
    }
  }

  const changes = netChangedFiles(turns, rounds);
  return {
    criteriaPassed,
    criteriaTotal,
    newTestAdded,
    newTestCount,
    keptImprovements,
    totalImprovements: (loop.improvements ?? []).length,
    changedFiles: changes.files,
    added: changes.added,
    removed: changes.removed,
    conclusion,
    steps,
  };
}

export function roundsKey(loop: MobileLoop): string {
  const turns = [...loop.iterations, ...(loop.improvements ?? [])].map((it) => `${it.runId ?? ''}:${it.outcome}:${it.changedFiles}`);
  return [
    loop.id,
    loop.state,
    loop.progress?.step ?? '',
    loop.progress?.since ?? '',
    String(loop.limitRuns?.length ?? 0),
    ...turns,
  ].join('|');
}

export function isTurning(loop: Pick<MobileLoop, 'state' | 'progress'>): boolean {
  return loop.state === 'running' && ['build', 'repair', 'improve'].includes(loop.progress?.step ?? '');
}

// ── Defensive wire parsers ──────────────────────────────────────────────────

function text(value: unknown): string | undefined {
  return typeof value === 'string' ? value : undefined;
}

function num(value: unknown, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

function obj(value: unknown): Record<string, unknown> | undefined {
  return value !== null && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : undefined;
}

function strings(value: unknown): string[] {
  return list(value).filter((v): v is string => typeof v === 'string');
}

const LOOP_STATES = new Set<string>(['draft', 'running', 'paused', 'passed', 'failed', 'stopped']);
const CRITERION_STATUSES = new Set<string>(['pending', 'passed', 'failed']);
const ITERATION_OUTCOMES = new Set<string>(['running', 'passed', 'failed', 'stopped']);
const IMPROVEMENT_OUTCOMES = new Set<string>(['running', 'kept', 'reverted', 'nothing', 'unfinished']);
const VERDICTS = new Set<string>(['met', 'notMet', 'unavailable']);

function parseCriterion(value: unknown): MobileLoopCriterion | undefined {
  const raw = obj(value);
  const id = text(raw?.id);
  if (!raw || !id) return undefined;
  const checkRaw = obj(raw.check);
  const evRaw = obj(raw.evidence);
  const status: CriterionStatus =
    typeof raw.status === 'string' && CRITERION_STATUSES.has(raw.status) ? (raw.status as CriterionStatus) : 'pending';
  return {
    id,
    text: text(raw.text) ?? '',
    check: {
      kind: text(checkRaw?.kind) ?? 'command',
      name: text(checkRaw?.name) ?? null,
      command: text(checkRaw?.command) ?? null,
      cwd: text(checkRaw?.cwd) ?? null,
    },
    level: text(raw.level) ?? 'L2',
    status,
    evidence: evRaw
      ? {
          level: text(evRaw.level) ?? 'L2',
          summary: text(evRaw.summary) ?? '',
          at: text(evRaw.at) ?? '',
          ...(typeof evRaw.durationMs === 'number' ? { durationMs: evRaw.durationMs } : {}),
        }
      : null,
  };
}

function parseIteration(value: unknown): MobileLoopIteration | undefined {
  const raw = obj(value);
  if (!raw || typeof raw.n !== 'number') return undefined;
  const outcome: IterationOutcome =
    typeof raw.outcome === 'string' && ITERATION_OUTCOMES.has(raw.outcome) ? (raw.outcome as IterationOutcome) : 'stopped';
  const flaky = strings(raw.flaky);
  return {
    n: raw.n,
    kind: text(raw.kind) ?? 'build',
    runId: text(raw.runId) ?? null,
    startedAt: text(raw.startedAt) ?? '',
    finishedAt: text(raw.finishedAt) ?? null,
    outcome,
    failed: strings(raw.failed),
    ...(flaky.length > 0 ? { flaky } : {}),
    changedFiles: num(raw.changedFiles),
    added: num(raw.added),
    removed: num(raw.removed),
    costUsd: num(raw.costUsd),
  };
}

function parseImprovement(value: unknown): MobileLoopImprovement | undefined {
  const raw = obj(value);
  if (!raw || typeof raw.round !== 'number') return undefined;
  const outcome: ImprovementOutcome =
    typeof raw.outcome === 'string' && IMPROVEMENT_OUTCOMES.has(raw.outcome) ? (raw.outcome as ImprovementOutcome) : 'unfinished';
  const failed = strings(raw.failed);
  const flags = strings(raw.flags);
  const proposal = text(raw.proposal);
  return {
    round: raw.round,
    lens: text(raw.lens) ?? '',
    runId: text(raw.runId) ?? null,
    ...(proposal ? { proposal } : {}),
    startedAt: text(raw.startedAt) ?? '',
    finishedAt: text(raw.finishedAt) ?? null,
    outcome,
    changedFiles: num(raw.changedFiles),
    added: num(raw.added),
    removed: num(raw.removed),
    costUsd: num(raw.costUsd),
    ...(failed.length > 0 ? { failed } : {}),
    ...(flags.length > 0 ? { flags } : {}),
  };
}

function parseJudgement(value: unknown): MobileLoopJudgement | undefined {
  const raw = obj(value);
  if (!raw) return undefined;
  const verdict: LoopVerdict =
    typeof raw.verdict === 'string' && VERDICTS.has(raw.verdict) ? (raw.verdict as LoopVerdict) : 'unavailable';
  return {
    at: text(raw.at) ?? '',
    verdict,
    reason: text(raw.reason) ?? '',
    agent: text(raw.agent) ?? null,
    model: text(raw.model) ?? null,
    ...(raw.sameAgent === true ? { sameAgent: true } : {}),
    costUsd: num(raw.costUsd),
  };
}

function parseProposal(value: unknown): MobileLoopProposal | undefined {
  const raw = obj(value);
  const id = text(raw?.id);
  const title = text(raw?.title);
  if (!raw || !id || !title) return undefined;
  const decidedAt = text(raw.decidedAt);
  return {
    id,
    stage: text(raw.stage) ?? 'direction',
    round: num(raw.round),
    at: text(raw.at) ?? '',
    title,
    why: text(raw.why) ?? '',
    change: text(raw.change) ?? '',
    others: strings(raw.others),
    sources: list(raw.sources).flatMap((item): MobileLoopProposalSource[] => {
      const source = obj(item);
      const name = text(source?.name);
      if (!source || !name) return [];
      const url = text(source.url);
      return [{ name, ...(url && /^https?:\/\//i.test(url) ? { url } : {}), lesson: text(source.lesson) ?? '' }];
    }),
    // Only a state this app knows may put up buttons.
    status: text(raw.status) ?? '',
    ...(raw.auto === true ? { auto: true } : {}),
    ...(decidedAt ? { decidedAt } : {}),
  };
}

function parseProposalAsk(value: unknown): MobileLoopProposalAsk | undefined {
  const raw = obj(value);
  if (!raw) return undefined;
  const reason = text(raw.reason);
  const agent = text(raw.agent);
  return {
    stage: text(raw.stage) ?? 'direction',
    round: num(raw.round),
    at: text(raw.at) ?? '',
    outcome: text(raw.outcome) ?? 'unavailable',
    ...(reason ? { reason } : {}),
    ...(agent ? { agent } : {}),
  };
}

function parseProposals(value: unknown): MobileLoopProposals | undefined {
  const raw = obj(value);
  if (!raw) return undefined;
  return {
    autoAccept: raw.autoAccept === true,
    items: list(raw.items).flatMap((item) => parseProposal(item) ?? []),
    asks: list(raw.asks).flatMap((item) => parseProposalAsk(item) ?? []),
  };
}

/** A point there is something to say about: one that waits, or is saved. */
function parseNextLoopPoint(value: unknown): MobileNextLoopPoint | undefined {
  const raw = obj(value);
  const situation = text(raw?.situation);
  const action = text(raw?.action);
  if (!raw || !situation || !action || (raw.state !== 'proposed' && raw.state !== 'saved')) return undefined;
  const agent = text(raw.agent);
  return {
    at: text(raw.at) ?? '',
    state: raw.state,
    situation,
    action,
    evidence: list(raw.evidence).flatMap((item): MobileLoopPointFact[] => {
      const fact = obj(item);
      const kind = text(fact?.kind);
      if (!fact || !kind) return [];
      const criterion = text(fact.criterion);
      return [{ kind, n: num(fact.n), ...(criterion ? { criterion } : {}), text: text(fact.text) ?? '', times: num(fact.times, 1) }];
    }),
    ...(agent ? { agent } : {}),
  };
}

function parseUsedPoints(value: unknown): MobileLoopUsedPoint[] {
  return list(value).flatMap((item) => {
    const raw = obj(item);
    const id = text(raw?.id);
    const words = text(raw?.text);
    return id && words ? [{ id, text: words }] : [];
  });
}

function parseGuard(value: unknown): MobileLoopGuard {
  const raw = obj(value);
  return {
    protectedFiles: num(raw?.protectedFiles),
    touched: strings(raw?.touched),
    testsAtStart: num(raw?.testsAtStart),
    testsNow: num(raw?.testsNow),
    skipsAdded: num(raw?.skipsAdded),
    flags: strings(raw?.flags),
    ...(raw?.unavailable === true ? { unavailable: true } : {}),
    ...(text(raw?.unavailableReason) ? { unavailableReason: text(raw?.unavailableReason) } : {}),
  };
}

function parseLimitRun(value: unknown): MobileLoopLimitRun | undefined {
  const raw = obj(value);
  const startedAt = text(raw?.startedAt);
  if (!raw || !startedAt) return undefined;
  return {
    kind: text(raw.kind) ?? 'build',
    n: num(raw.n),
    lens: text(raw.lens) ?? null,
    runId: text(raw.runId) ?? null,
    startedAt,
    finishedAt: text(raw.finishedAt) ?? null,
    changedFiles: num(raw.changedFiles),
    added: num(raw.added),
    removed: num(raw.removed),
    costUsd: num(raw.costUsd),
    ...(raw.inTurn === true ? { inTurn: true } : {}),
  };
}

function parseAgentNote(value: unknown): MobileLoopAgentNote | undefined {
  const raw = obj(value);
  const id = text(raw?.id);
  const body = text(raw?.text);
  if (!raw || !id || !body) return undefined;
  return {
    id,
    at: text(raw.at) ?? '',
    from: text(raw.from) ?? 'agent',
    fromPaneId: text(raw.fromPaneId) ?? null,
    text: body,
    ...(raw.delivered === true ? { delivered: true } : {}),
  };
}

function parseProgress(value: unknown): MobileLoopProgress | undefined {
  const raw = obj(value);
  const step = text(raw?.step);
  if (!raw || !step) return undefined;
  const checks: MobileLoopCheckProgress[] = list(raw.checks).flatMap((item) => {
    const c = obj(item);
    const id = text(c?.id);
    if (!c || !id) return [];
    const entry: MobileLoopCheckProgress = { id, state: text(c.state) ?? 'waiting' };
    const startedAt = text(c.startedAt);
    if (startedAt) entry.startedAt = startedAt;
    if (typeof c.durationMs === 'number' && Number.isFinite(c.durationMs)) entry.durationMs = c.durationMs;
    const summary = text(c.summary);
    if (summary) entry.summary = summary;
    const line = text(c.line);
    if (line) entry.line = line;
    return [entry];
  });
  const progress: MobileLoopProgress = { step, since: text(raw.since) ?? '' };
  const agent = text(raw.agent);
  if (agent) progress.agent = agent;
  if (checks.length > 0) progress.checks = checks;
  return progress;
}

const MERGE_STAGES: ReadonlySet<string> = new Set(['resolving', 'checking', 'repairing', 'merging', 'stuck']);

function parseMergeStep(value: unknown): MobileLoopMergeStep | undefined {
  const raw = obj(value);
  if (!raw || typeof raw.stage !== 'string' || !MERGE_STAGES.has(raw.stage)) return undefined;
  const step: MobileLoopMergeStep = {
    stage: raw.stage as MobileLoopMergeStep['stage'],
    attempt: Math.max(0, num(raw.attempt)),
    startedAt: text(raw.startedAt) ?? '',
  };
  const at = text(raw.at);
  if (at) step.at = at;
  const note = text(raw.note);
  if (note) step.note = note;
  const failed = strings(raw.failed);
  if (failed.length > 0) step.failed = failed;
  return step;
}

export function parseLoop(value: unknown): MobileLoop | undefined {
  const raw = obj(value);
  const id = text(raw?.id);
  if (!raw || !id) return undefined;
  const state: LoopState = typeof raw.state === 'string' && LOOP_STATES.has(raw.state) ? (raw.state as LoopState) : 'stopped';
  const limitsRaw = obj(raw.limits);
  const improveRaw = obj(raw.improve);
  const baselineRaw = obj(raw.baseline);
  const loop: MobileLoop = {
    id,
    paneId: text(raw.paneId) ?? '',
    workspaceId: text(raw.workspaceId) ?? '',
    title: text(raw.title) ?? '',
    goal: text(raw.goal) ?? '',
    state,
    phase: text(raw.phase) ?? 'build',
    criteria: list(raw.criteria).flatMap((c) => parseCriterion(c) ?? []),
    limits: {
      maxIterations: Math.max(1, num(limitsRaw?.maxIterations, 10)),
      maxMinutes: Math.max(0, num(limitsRaw?.maxMinutes, 360)),
      maxCostUsd: Math.max(0, num(limitsRaw?.maxCostUsd, 5)),
    },
    iterations: list(raw.iterations).flatMap((it) => parseIteration(it) ?? []),
    guard: parseGuard(raw.guard),
    costUsd: num(raw.costUsd),
    startedAt: text(raw.startedAt) ?? null,
    finishedAt: text(raw.finishedAt) ?? null,
    stopReason: text(raw.stopReason) ?? null,
    pauseReason: text(raw.pauseReason) ?? null,
    baseCommit: text(raw.baseCommit) ?? null,
  };
  const workspace = text(raw.workspace);
  if (workspace) loop.workspace = workspace;
  const branch = text(raw.branch);
  if (branch) loop.branch = branch;
  const baseBranch = text(raw.baseBranch);
  if (baseBranch) loop.baseBranch = baseBranch;
  if (typeof raw.paneOpen === 'boolean') loop.paneOpen = raw.paneOpen;
  // MC-293: a loop from a computer the host is connected to: named with that computer, shown without controls.
  const computer = text(raw.computer);
  if (computer) loop.computer = computer;
  if (raw.readOnly === true) loop.readOnly = true;
  if (raw.pausing === true) loop.pausing = true;
  if (typeof raw.activeMinutes === 'number' && Number.isFinite(raw.activeMinutes)) loop.activeMinutes = raw.activeMinutes;
  const activeAt = text(raw.activeAt);
  if (activeAt) loop.activeAt = activeAt;
  if (raw.requireNewTest === true) loop.requireNewTest = true;
  const bot = text(raw.bot);
  if (bot) loop.bot = bot;
  const usageLimitFallback = text(raw.usageLimitFallback);
  if (usageLimitFallback) loop.usageLimitFallback = usageLimitFallback;
  const limitResetsAt = text(raw.limitResetsAt);
  if (limitResetsAt) loop.limitResetsAt = limitResetsAt;
  const switchedFromProvider = text(raw.switchedFromProvider);
  if (switchedFromProvider) loop.switchedFromProvider = switchedFromProvider;
  const mergedCommit = text(raw.mergedCommit);
  if (mergedCommit) loop.mergedCommit = mergedCommit;
  const mergedBaseBranch = text(raw.mergedBaseBranch);
  if (mergedBaseBranch) loop.mergedBaseBranch = mergedBaseBranch;
  const mergeStep = parseMergeStep(raw.mergeStep);
  if (mergeStep) loop.mergeStep = mergeStep;
  const completedAt = text(raw.completedAt);
  if (completedAt) loop.completedAt = completedAt;
  const judge = text(raw.judge);
  if (judge) loop.judge = judge;
  const improveEnd = text(raw.improveEnd);
  if (improveEnd) loop.improveEnd = improveEnd;
  if (improveRaw) {
    loop.improve = { lenses: strings(improveRaw.lenses), rounds: num(improveRaw.rounds) };
  }
  if (baselineRaw) {
    loop.baseline = { at: text(baselineRaw.at) ?? '', passed: strings(baselineRaw.passed), failed: strings(baselineRaw.failed) };
  }
  const improvements = list(raw.improvements).flatMap((imp) => parseImprovement(imp) ?? []);
  if (improvements.length > 0) loop.improvements = improvements;
  const limitRuns = list(raw.limitRuns).flatMap((item) => parseLimitRun(item) ?? []);
  if (limitRuns.length > 0) loop.limitRuns = limitRuns;
  const agentNotes = list(raw.agentNotes).flatMap((item) => parseAgentNote(item) ?? []);
  if (agentNotes.length > 0) loop.agentNotes = agentNotes;
  const judgements = list(raw.judgements).flatMap((j) => parseJudgement(j) ?? []);
  if (judgements.length > 0) loop.judgements = judgements;
  const proposals = parseProposals(raw.proposals);
  if (proposals) loop.proposals = proposals;
  const nextLoopPoint = parseNextLoopPoint(raw.nextLoopPoint);
  if (nextLoopPoint) loop.nextLoopPoint = nextLoopPoint;
  const usedPoints = parseUsedPoints(raw.usedPoints);
  if (usedPoints.length > 0) loop.usedPoints = usedPoints;
  const progress = parseProgress(raw.progress);
  if (progress) loop.progress = progress;
  return loop;
}

export function parseLoops(value: unknown): MobileLoops {
  const raw = obj(value);
  const enabled = raw?.enabled === true;
  return {
    protocol: typeof raw?.protocol === 'number' ? raw.protocol : 1,
    enabled,
    // Off hides every entry, as on the desktop (MC-245). A host older than 0.7.0 still sends its loops while off,
    // so they are dropped here and neither the list, the badge nor the dashboard counts them.
    loops: enabled ? list(raw?.loops).flatMap((item) => parseLoop(item) ?? []) : [],
  };
}

function parseRound(value: unknown): MobileLoopRound | undefined {
  const raw = obj(value);
  if (!raw) return undefined;
  const plan: MobileLoopRoundStep[] = list(raw.plan).flatMap((item) => {
    const s = obj(item);
    const stepText = text(s?.text);
    if (!s || stepText === undefined) return [];
    const entry: MobileLoopRoundStep = { text: stepText, status: text(s.status) ?? '', files: num(s.files) };
    const startedAt = text(s.startedAt);
    if (startedAt) entry.startedAt = startedAt;
    const endedAt = text(s.endedAt);
    if (endedAt) entry.endedAt = endedAt;
    return [entry];
  });
  const said: MobileLoopRoundSaid[] = list(raw.said).flatMap((item) => {
    const s = obj(item);
    const line = text(s?.text);
    if (!s || line === undefined) return [];
    const at = text(s.at);
    return [at ? { at, text: line } : { text: line }];
  });
  const uses: Record<string, number> = {};
  const usesRaw = obj(raw.uses);
  if (usesRaw) {
    for (const [k, v] of Object.entries(usesRaw)) {
      if (typeof v === 'number' && Number.isFinite(v) && v > 0) uses[k] = v;
    }
  }
  const helpers: MobileLoopRoundHelper[] = list(raw.helpers).flatMap((item) => {
    const h = obj(item);
    const title = text(h?.title);
    if (!h || !title) return [];
    return [{ title, status: text(h.status) ?? '' }];
  });
  const files: MobileLoopRoundFile[] = list(raw.files).flatMap((item) => {
    const f = obj(item);
    const path = text(f?.path);
    if (!f || !path) return [];
    const entry: MobileLoopRoundFile = { path, status: text(f.status) ?? 'M' };
    const oldPath = text(f.oldPath);
    if (oldPath) entry.oldPath = oldPath;
    if (typeof f.added === 'number' && Number.isFinite(f.added)) entry.added = f.added;
    if (typeof f.removed === 'number' && Number.isFinite(f.removed)) entry.removed = f.removed;
    return [entry];
  });
  const checks: MobileLoopRoundCheck[] = list(raw.checks).flatMap((item) => {
    const c = obj(item);
    const id = text(c?.id);
    if (!c || !id) return [];
    const entry: MobileLoopRoundCheck = { id, summary: text(c.summary) ?? '', durationMs: num(c.durationMs) };
    if (typeof c.passed === 'boolean') entry.passed = c.passed;
    return [entry];
  });
  const round: MobileLoopRound = {
    runId: text(raw.runId) ?? '',
    asked: text(raw.asked) ?? '',
    plan,
    said,
    uses,
    helpers,
    answer: text(raw.answer) ?? '',
    files,
    more: num(raw.more),
    checks,
    live: raw.live === true,
  };
  const base = text(raw.base);
  if (base) round.base = base;
  const tree = text(raw.tree);
  if (tree) round.tree = tree;
  return round;
}

export function parseLoopRounds(value: unknown): MobileLoopRounds {
  const raw = obj(value);
  const rounds: Record<string, MobileLoopRound> = {};
  const mapRaw = obj(raw?.rounds);
  if (mapRaw) {
    for (const [key, item] of Object.entries(mapRaw)) {
      const parsed = parseRound(item);
      if (parsed) rounds[key] = parsed;
    }
  }
  const live = raw?.live ? (parseRound(raw.live) ?? null) : null;
  return {
    protocol: typeof raw?.protocol === 'number' ? raw.protocol : 1,
    rounds,
    live,
  };
}

export function parseLoopDraft(value: unknown): MobileLoopDraft {
  const raw = obj(value);
  const limitsRaw = obj(raw?.limits);
  const rawIterations = num(limitsRaw?.maxIterations, DEFAULT_LIMITS.maxIterations);
  const rawMinutes = num(limitsRaw?.maxMinutes, DEFAULT_LIMITS.maxMinutes);
  const rawCost = num(limitsRaw?.maxCostUsd, DEFAULT_LIMITS.maxCostUsd);
  const usedPoints = parseUsedPoints(raw?.usedPoints);
  return {
    id: text(raw?.id) ?? 'draft',
    workspaceId: text(raw?.workspaceId) ?? '',
    goal: text(raw?.goal) ?? '',
    criteria: list(raw?.criteria).flatMap((c) => parseCriterion(c) ?? []),
    limits: {
      maxIterations: rawIterations >= LOOP_LIMITS.iterations[0] ? rawIterations : DEFAULT_LIMITS.maxIterations,
      maxMinutes: rawMinutes >= LOOP_LIMITS.minutes[0] ? rawMinutes : DEFAULT_LIMITS.maxMinutes,
      maxCostUsd: rawCost >= LOOP_LIMITS.costUsd[0] ? rawCost : DEFAULT_LIMITS.maxCostUsd,
    },
    ...(usedPoints.length > 0 ? { usedPoints } : {}),
  };
}
