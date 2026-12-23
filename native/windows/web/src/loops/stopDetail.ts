// MC-274: why a loop stopped, in plain words: one sentence per criterion it is about (naming the criterion, its command and folder),
// the fixes for its reason, and the details (command, folder, exit code, output tail) the card shows. Built from the record's
// `stopDetail`; a record from before it (only `stopReason`) still gets a sentence and its fixes.
import type { Translate } from '../i18n/locale';
import type { LoopRecord, LoopStopCriterion } from './types';

const CAUSE_KEYS: Readonly<Record<string, string>> = {
  commandNotFound: 'loop.ui.why.cause.commandNotFound',
  couldNotStart: 'loop.ui.why.cause.couldNotStart',
  noPackageJson: 'loop.ui.why.cause.noPackageJson',
  missingScript: 'loop.ui.why.cause.missingScript',
  noCargoToml: 'loop.ui.why.cause.noCargoToml',
  noGoMod: 'loop.ui.why.cause.noGoMod',
  timedOut: 'loop.ui.why.cause.timedOut',
  failed: 'loop.ui.why.cause.failed',
};

/** The reasons a sentence per criterion is written for, and the sentence when the record names none. */
const CRITERION_SENTENCES: Readonly<Record<string, { each: string; none: string }>> = {
  criterionUnrunnable: { each: 'loop.ui.why.sentence.unrunnable', none: 'loop.ui.why.sentence.unrunnableAny' },
  sameFailure: { each: 'loop.ui.why.sentence.sameFailure', none: 'loop.ui.why.sentence.sameFailureAny' },
  maxIterations: { each: 'loop.ui.why.sentence.maxIterations', none: 'loop.ui.why.sentence.maxIterationsAny' },
};

/** The limits: one sentence for the limit, then one for each criterion still failing. */
const LIMIT_SENTENCES: Readonly<Record<string, string>> = {
  budget: 'loop.ui.why.sentence.budget',
  maxCost: 'loop.ui.why.sentence.maxCost',
  maxMinutes: 'loop.ui.why.sentence.maxMinutes',
};

const FIX_KEYS: Readonly<Record<string, readonly string[]>> = {
  criterionUnrunnable: [
    'loop.ui.why.fix.installTool',
    'loop.ui.why.fix.useVenv',
    'loop.ui.why.fix.checkFolder',
    'loop.ui.why.fix.restartCriteria',
  ],
  sameFailure: ['loop.ui.why.fix.readOutput', 'loop.ui.why.fix.adjustGoal'],
  maxIterations: ['loop.ui.why.fix.readOutput', 'loop.ui.why.fix.raiseLimit'],
  maxMinutes: ['loop.ui.why.fix.readOutput', 'loop.ui.why.fix.raiseLimit'],
  maxCost: ['loop.ui.why.fix.readOutput', 'loop.ui.why.fix.raiseLimit'],
  budget: ['loop.ui.why.fix.budget', 'loop.ui.why.fix.readOutput'],
  prepareFailed: ['loop.ui.why.fix.setup', 'loop.ui.why.fix.setupOutput'],
  repairEnded: ['loop.ui.why.fix.repairEnded'],
  paneClosed: ['loop.ui.why.fix.paneClosed'],
};

export interface WhyStopped {
  reason: string;
  sentences: string[];
  fixes: string[];
  criteria: LoopStopCriterion[];
  /** prepareFailed: the setup command and its output's end. */
  command?: string;
  output?: string;
  /** A new loop with the same goal (the create sheet, its criteria proposed again) helps here. */
  offersRestart: boolean;
}

/** The words for a criterion's folder ("server folder"), or for the top folder when it has none. */
export function folderWords(cwd: string | null | undefined, t: Translate): string {
  const folder = (cwd ?? '').trim();
  return folder && folder !== '.' ? t('loop.ui.why.folder', { folder }) : t('loop.ui.why.rootFolder');
}

/** What a failed check's own words say, in a short phrase. */
export function causeWords(criterion: Pick<LoopStopCriterion, 'cause' | 'exitCode'>, t: Translate): string {
  const key = CAUSE_KEYS[criterion.cause] ?? 'loop.ui.why.cause.failed';
  return t(key, { code: criterion.exitCode ?? '?' });
}

/** Where the stop happened (the check before the start, the third turn, …). */
export function stopPhaseWords(phase: string | null | undefined, iteration: number | null | undefined, t: Translate): string {
  switch (phase) {
    case 'prepare': return t('loop.ui.why.phase.prepare');
    case 'baseline': return t('loop.ui.why.phase.baseline');
    case 'improve': return t('loop.ui.why.phase.improve');
    case 'judge': return t('loop.ui.why.phase.judge');
    default: return t('loop.ui.why.phase.iteration', { n: iteration ?? 1 });
  }
}

/** The criteria of a record from before `stopDetail`: the deciding ones that failed last, with their evidence. */
function criteriaOfRecord(loop: Pick<LoopRecord, 'criteria'>): LoopStopCriterion[] {
  return loop.criteria
    .filter((c) => c.status === 'failed' && c.check.kind !== 'checklist')
    .map((c) => ({
      id: c.id,
      title: c.text,
      command: c.check.command ?? null,
      cwd: c.check.cwd ?? null,
      cause: 'failed',
      said: c.evidence?.summary?.split('\n')[0] ?? '',
      output: c.evidence?.summary ?? '',
    }));
}

function criterionVars(c: LoopStopCriterion, t: Translate): Record<string, string> {
  const folder = folderWords(c.cwd, t);
  const command = (c.command ?? '').trim();
  return { title: c.title, where: command ? `${command}, ${folder}` : folder, cause: causeWords(c, t) };
}

/** MC-274: why `loop` stopped, or null when it did not stop (running, paused, passed). */
export function whyStopped(
  loop: Pick<LoopRecord, 'state' | 'stopReason' | 'stopDetail' | 'criteria' | 'limits' | 'iterations'>,
  t: Translate,
): WhyStopped | null {
  if (loop.state !== 'failed' && loop.state !== 'stopped') return null;
  const detail = loop.stopDetail ?? null;
  const reason = String(detail?.reason ?? loop.stopReason ?? '');
  if (!reason || reason === 'passed') return null;
  const named = detail?.criteria ?? (detail ? [] : criteriaOfRecord(loop));
  const criteria = reason === 'person' || reason === 'paneClosed' || reason === 'prepareFailed' || reason === 'repairEnded' ? [] : named;
  const message = (detail?.message ?? '').trim();
  const phase = stopPhaseWords(detail?.phase, detail?.iteration ?? (loop.iterations.length || null), t);
  const sentences: string[] = [];
  const perCriterion = Object.prototype.hasOwnProperty.call(CRITERION_SENTENCES, reason) ? CRITERION_SENTENCES[reason] : undefined;
  // MC-527: a failure that came back after others in between names the turn it was seen in first.
  const returned = reason === 'sameFailure' ? detail?.returnedRound ?? null : null;
  if (perCriterion && returned !== null) {
    for (const c of criteria) sentences.push(t('loop.ui.why.sentence.returnedFailure', { ...criterionVars(c, t), n: returned }));
    if (criteria.length === 0) sentences.push(t('loop.ui.why.sentence.returnedFailureAny', { n: returned }));
  } else if (perCriterion) {
    for (const c of criteria) sentences.push(t(perCriterion.each, { ...criterionVars(c, t), max: loop.limits.maxIterations }));
    if (criteria.length === 0) sentences.push(t(perCriterion.none, { max: loop.limits.maxIterations }));
  } else if (Object.prototype.hasOwnProperty.call(LIMIT_SENTENCES, reason) && LIMIT_SENTENCES[reason]) {
    sentences.push(t(LIMIT_SENTENCES[reason]));
    for (const c of criteria) sentences.push(t('loop.ui.why.sentence.stillFailing', criterionVars(c, t)));
  } else if (reason === 'prepareFailed') {
    const command = (detail?.command ?? '').trim();
    if (command) sentences.push(t('loop.ui.why.sentence.prepareCommand', { command }));
    else if (message) sentences.push(t('loop.ui.why.sentence.prepare', { message }));
    else sentences.push(t('loop.ui.why.sentence.prepareAny'));
  } else if (reason === 'repairEnded') {
    const n = detail?.iteration ?? (loop.iterations.length || 1);
    sentences.push(message ? t('loop.ui.why.sentence.repairEndedSaid', { n, message }) : t('loop.ui.why.sentence.repairEnded', { n }));
  } else if (reason === 'paneClosed') {
    sentences.push(t('loop.ui.why.sentence.paneClosed', { phase }));
  } else if (reason === 'person') {
    sentences.push(t('loop.ui.why.sentence.person', { phase }));
  } else {
    return { reason, sentences: [message || reason], fixes: [], criteria: [], offersRestart: false };
  }
  // A judge that said no until the limit: its last words.
  if (message && reason !== 'prepareFailed' && reason !== 'repairEnded') sentences.push(t('loop.ui.why.sentence.judgeSaid', { message }));
  return {
    reason,
    sentences,
    fixes: (FIX_KEYS[reason] ?? []).map((key) => t(key)),
    criteria,
    command: reason === 'prepareFailed' ? (detail?.command ?? undefined) || undefined : undefined,
    output: reason === 'prepareFailed' ? detail?.output || undefined : undefined,
    offersRestart: reason !== 'person',
  };
}
