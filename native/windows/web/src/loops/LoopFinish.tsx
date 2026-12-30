// MC-231: the end of a loop: the final report's "what it did" and "what changed", and the bar under it that merges, hands off to the main project/release, then finishes the loop.
import { memo, useEffect, useState } from 'react';
import { useServices } from '../app/context';
import { Markdown } from '../conversation/MarkdownView';
import { useReferenceClick, useReferenceKey } from '../conversation/referenceClick';
import { Icon } from '../icons/Icon';
import { MERGE_ATTEMPTS, MERGE_STAGES, formatElapsed, sanitizeDisplayText, verdictChip } from './model';
import { useNow } from './useNow';
import { turnLabel } from './LoopRoundCard';
import { reportSteps, type LoopReportSummary as ReportData } from './report';
import { whyTurn, type LoopRoundsAnswer } from './rounds';
import type { LoopMergeStep, LoopRecord } from './types';

/** How many turns the report tells before the rest is asked for. */
const STEPS_SHOWN = 6;

/** What a finished loop did, turn by turn, then what is different now. */
export const LoopFinalReport = memo(function LoopFinalReport({ loop, report, rounds, onJumpToTurn }: {
  loop: LoopRecord;
  report: ReportData;
  rounds: LoopRoundsAnswer | null;
  onJumpToTurn: (turnKey: string) => void;
}) {
  const { t } = useServices();
  const [allSteps, setAllSteps] = useState(false);
  const [wholeResult, setWholeResult] = useState(false);
  useEffect(() => { setAllSteps(false); setWholeResult(false); }, [loop.id]);
  const onReferenceClick = useReferenceClick();
  const onReferenceKey = useReferenceKey();

  const steps = reportSteps(report.turns, rounds);
  const shown = allSteps ? steps : steps.slice(0, STEPS_SHOWN);
  const { conclusion, changes, criteria, improvements, latestJudgement } = report;
  const longResult = conclusion !== null && (conclusion.answer.length > 1800 || conclusion.answer.split('\n').length > 28);
  const judgeChip = latestJudgement ? verdictChip(latestJudgement.judgement, t) : null;
  const criteriaTone = criteria.failed > 0 ? 'err' : criteria.total > 0 && criteria.passed === criteria.total ? 'done' : 'stop';

  return (
    <>
      {steps.length > 0 && (
        <section className="loop-final-part" data-testid="loop-final-did">
          <h4 className="loop-final-label">{t('loop.ui.final.did')}</h4>
          <ol className="loop-final-steps">
            {shown.map(({ turn, index, summary }) => {
              const label = turnLabel(turn, loop, t);
              return (
                <li key={turn.key}>
                  <button type="button" className="loop-final-step" data-testid="loop-final-step" onClick={() => onJumpToTurn(turn.key)}>
                    <span className={'loop-dot tone-' + label.chip.tone} aria-hidden="true" />
                    <span className="loop-final-step-name">{label.name}</span>
                    <span className="loop-final-step-text">{sanitizeDisplayText(summary || whyTurn(loop, report.turns, index, t))}</span>
                    <span className={'loop-state-chip tone-' + label.chip.tone}>{label.chip.label}</span>
                  </button>
                </li>
              );
            })}
          </ol>
          {steps.length > STEPS_SHOWN && (
            <button type="button" className="link-button" aria-expanded={allSteps} onClick={() => setAllSteps((open) => !open)}>
              {allSteps ? t('loop.ui.round.fewer') : t('loop.ui.final.moreSteps', { count: steps.length - STEPS_SHOWN })}
            </button>
          )}
        </section>
      )}

      <section className="loop-final-part" data-testid="loop-final-changed">
        <h4 className="loop-final-label">{t('loop.ui.final.changed')}</h4>
        <div className="loop-final-outcome-strip" data-testid="loop-final-outcome-strip">
          {criteria.total > 0 && (
            <span className={'loop-state-chip tone-' + criteriaTone}>
              {t('loop.ui.report.metric.criteriaPassed', { passed: criteria.passed, total: criteria.total })}
            </span>
          )}
          {criteria.newTestAdded && (
            <span className="loop-state-chip tone-done">
              {t('loop.ui.report.newTestAdded', { count: criteria.newTestCount })}
            </span>
          )}
          {judgeChip && (
            <span className={'loop-state-chip tone-' + judgeChip.tone}>
              {t('loop.ui.judge.title')} · {judgeChip.label}
            </span>
          )}
          {improvements.kept > 0 && (
            <span className="loop-state-chip tone-done">
              {t('loop.ui.report.metric.improveKept', { kept: improvements.kept, total: improvements.total })}
            </span>
          )}
          {changes.files > 0 && (
            <span className="loop-meta-pill mono">
              {t('loop.ui.report.metric.filesCount', { count: changes.files })} (+{changes.added} −{changes.removed})
            </span>
          )}
          {loop.mergedCommit && (
            <span className="loop-state-chip tone-done mono" data-testid="loop-final-merged-sha">
              {t('loop.ui.state.merged')}
              {loop.mergedBaseBranch ? ` · ${sanitizeDisplayText(loop.mergedBaseBranch)}` : ''}
              {' · '}
              {sanitizeDisplayText(loop.mergedCommit.slice(0, 8))}
            </span>
          )}
        </div>
        {conclusion && (
          <div className="loop-final-result" data-testid="loop-report-conclusion" onClick={onReferenceClick} onKeyDown={onReferenceKey}>
            <div className={longResult && !wholeResult ? 'loop-final-result-cut' : undefined}>
              <Markdown text={conclusion.answer} />
            </div>
            {longResult && (
              <button type="button" className="link-button" aria-expanded={wholeResult} onClick={() => setWholeResult((open) => !open)}>
                {t(wholeResult ? 'loop.ui.round.fewer' : 'loop.ui.round.wholeAnswer')}
              </button>
            )}
          </div>
        )}
        {/* No answer was kept: the numbers say it. */}
        {!conclusion && (
          <p className="loop-detail-goal" data-testid="loop-final-facts">
            {changes.files > 0
              ? `${t('loop.ui.report.metric.filesCount', { count: changes.files })} (+${changes.added} −${changes.removed})`
              : t('loop.ui.report.metric.noChanges')}
          </p>
        )}
      </section>
    </>
  );
});

export type FinishStepState = 'done' | 'now' | 'later';

/** Computes mutually exclusive step states for `LoopFinishBar` so exactly one step is highlighted as active (`now`) at a time. */
export function finishStepStates(
  open: boolean,
  hasHandoff: boolean,
  handoffVisited: boolean,
  completed = false,
): { merge: FinishStepState; release: FinishStepState | null; close: FinishStepState } {
  // MC-249: completed by the person: every step is behind it.
  if (completed) {
    return { merge: 'done', release: hasHandoff ? 'done' : null, close: 'done' };
  }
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

/** MC-466: the merge's stages on the track: 충돌 해결 → 다시 검사 → 고치기 → 병합, then the tidy-up after it (정리). */
export const MERGE_TRACK_STAGES = [...MERGE_STAGES, 'cleaning'] as const;
export type MergeTrackStage = (typeof MERGE_TRACK_STAGES)[number];
/** `skip`: not needed this time (no conflict); `fail`: where a stuck step stopped. */
export type MergeTrackState = 'done' | 'now' | 'later' | 'skip' | 'fail';

/**
 * MC-466: where each stage of the merge is, or null when there is nothing to show (not merging, and the tidy-up is over).
 * `merging`: the person's merge is under way with no step yet (no conflict). `cleaning`: the tidy-up after the merge runs.
 * `resolved`: a conflict step ran on the way here, so the first stages were done rather than skipped.
 */
export function mergeTrackStates(
  step: LoopMergeStep | null | undefined,
  merging: boolean,
  cleaning: boolean,
  resolved = false,
): Record<MergeTrackStage, MergeTrackState> | null {
  const states = {} as Record<MergeTrackStage, MergeTrackState>;
  if (step) {
    // A stuck step that kept failing criteria gave up while repairing: it stays on that stage. Otherwise where it stopped cannot be told.
    const reached = step.stage === 'stuck' ? ((step.failed?.length ?? 0) > 0 ? 'repairing' : null) : step.stage;
    const at = reached ? MERGE_TRACK_STAGES.indexOf(reached as MergeTrackStage) : -1;
    MERGE_TRACK_STAGES.forEach((stage, index) => {
      states[stage] = at < 0 ? 'later' : index < at ? 'done' : index > at ? 'later' : step.stage === 'stuck' ? 'fail' : 'now';
    });
    return states;
  }
  if (!merging && !cleaning) return null;
  const before: MergeTrackState = resolved ? 'done' : 'skip';
  states.resolving = before;
  states.checking = before;
  states.repairing = before;
  states.merging = cleaning ? 'done' : 'now';
  states.cleaning = cleaning ? 'now' : 'later';
  return states;
}

/** MC-466: what the criteria's checks show on the activity line while the step checks them again. */
function checkPips(loop: LoopRecord): { state: 'ok' | 'bad' | 'run' | 'wait'; id: string }[] {
  if (loop.mergeStep?.stage !== 'checking') return [];
  return (loop.progress?.checks ?? []).map((check) => ({
    id: check.id,
    state: check.state === 'passed' ? 'ok' : check.state === 'failed' ? 'bad' : check.state === 'running' ? 'run' : 'wait',
  }));
}

/** MC-248 / MC-466: the merge as a live track: each stage a node on a rail, the one running spun and timed, a line under it saying what happens now. */
function MergeTrack({ loop, states, line }: {
  loop: LoopRecord;
  states: Record<MergeTrackStage, MergeTrackState>;
  line: string | null;
}) {
  const { t } = useServices();
  const step = loop.mergeStep ?? null;
  const nowStage = MERGE_TRACK_STAGES.find((stage) => states[stage] === 'now') ?? null;
  // Without a step there is no time from the host: the stage is timed from when it was first seen here.
  const [seen, setSeen] = useState<{ stage: string; at: number } | null>(null);
  useEffect(() => {
    setSeen((last) => (nowStage && last?.stage !== nowStage ? { stage: nowStage, at: Date.now() } : nowStage ? last : null));
  }, [nowStage]);
  const now = useNow(nowStage !== null, 1000);
  const since = step ? Date.parse(step.at || step.startedAt) : seen?.stage === nowStage ? seen.at : NaN;
  const stuck = step?.stage === 'stuck';
  const pips = checkPips(loop);
  const passed = pips.filter((pip) => pip.state === 'ok').length;
  return (
    <div className="loop-merge-step" data-testid="loop-merge-step" data-stage={step?.stage ?? nowStage ?? 'done'}>
      <span className="loop-merge-step-title">{t(step ? 'loop.ui.merge.title' : 'loop.ui.finish.stepMerge')}</span>
      <ol className="loop-merge-track" aria-label={t('loop.ui.merge.title')}>
        {MERGE_TRACK_STAGES.map((stage, index) => {
          const state = states[stage];
          const live = state === 'now';
          const attempt = live && step && (stage === 'resolving' || stage === 'repairing')
            ? t('loop.ui.merge.attempt', { attempt: step.attempt, max: MERGE_ATTEMPTS }) : null;
          const meta = state === 'skip' ? t('loop.ui.merge.skipped')
            : live && Number.isFinite(since) ? [formatElapsed(now - since, t), attempt].filter(Boolean).join(' · ')
              : null;
          return (
            <li key={stage} className={state} aria-current={live ? 'step' : undefined} data-stage={stage}>
              <span className="loop-merge-rail" aria-hidden="true"><i /></span>
              <span className="loop-merge-node" aria-hidden="true">
                {state === 'done' ? <Icon name="check" size={12} weight={2.6} /> : state === 'skip' ? '–' : index + 1}
              </span>
              <span className="loop-merge-name">{t(`loop.ui.merge.stage.${stage}`)}</span>
              {meta && <span className="loop-merge-meta">{meta}</span>}
            </li>
          );
        })}
      </ol>
      {line && (
        <p className={'loop-merge-activity' + (stuck ? ' stuck' : '')} role="status" data-testid="loop-merge-note">
          <span className={`tone-dot ${stuck ? 'dot-wait' : 'dot-run'}`} aria-hidden="true" />
          <span className="loop-merge-activity-text">{line}</span>
          {pips.length > 0 && (
            <span className="loop-merge-pips" title={t('loop.ui.merge.checksPassed', { passed, total: pips.length })}>
              {pips.map((pip) => <span key={pip.id} className={'loop-merge-pip ' + pip.state} />)}
            </span>
          )}
        </p>
      )}
    </div>
  );
}

/** Under the report of a loop that passed, always in sight: merge its work, hand off to main project/release, then finish the loop. */
export const LoopFinishBar = memo(function LoopFinishBar({
  loop, report, onViewPane, onDiscard, busy = false, mergeAction = null, baseBranch, onMerge, onCloseLoop, onResolve, mergeBlocked = false, mergeNote = null,
  onCreatePr, onOpenChecks, onOpenGit, onOpenTasks, onOpenWorkMap, merging = false, onRequestRelease, releaseNote = null,
}: {
  loop: LoopRecord;
  report: ReportData;
  onViewPane: () => void;
  /** MC-191: offered beside merging when the loop's own bot holds unmerged work. */
  onDiscard?: () => void;
  busy?: boolean;
  /** MC-203: the bot pane's merge offered for unmerged work (null: none to offer now). */
  mergeAction?: 'merge' | 'commitMerge' | null;
  baseBranch?: string;
  onMerge?: () => void;
  onCloseLoop?: () => void;
  /** MC-206: offered after a merge was refused for a conflict: the bot is asked to resolve it; the merge then steps back to 다시 병합. */
  onResolve?: () => void;
  /** MC-206: the bot is working in its pane: no merge until it is done. */
  mergeBlocked?: boolean;
  /** MC-206: why the last merge did not happen, or what happens now (the bot resolving). */
  mergeNote?: string | null;
  /** Open a pull request from the loop's branch before merging. */
  onCreatePr?: () => void;
  /** Open pre-merge checks in Git Workbench for the loop's worktree. */
  onOpenChecks?: () => void;
  /** Handoff after merge: open main project Git Workbench (push/tag/release). */
  onOpenGit?: () => void;
  /** Handoff after merge: open main project release tasks. */
  onOpenTasks?: () => void;
  /** Handoff after merge: open main project Work Map. */
  onOpenWorkMap?: () => void;
  /** MC-466: the person's merge is under way (before the host has a step to show, or with no conflict at all). */
  merging?: boolean;
  /** MC-467: handoff after merge: ask the main workspace's agent to release the way the project does. */
  onRequestRelease?: () => void;
  /** MC-467: what the release handoff said (sent to whom, or that the project has no release task). */
  releaseNote?: string | null;
}) {
  const { t } = useServices();
  const [handoffVisited, setHandoffVisited] = useState(false);
  useEffect(() => { setHandoffVisited(false); }, [loop.id]);
  const { review } = report;
  const open = review === 'open';
  const merges = open && mergeAction !== null && onMerge !== undefined;
  const knownBase = sanitizeDisplayText((loop.mergedBaseBranch || baseBranch || '').trim());
  const base = knownBase || 'main';
  const hasHandoff = Boolean(onOpenGit || onOpenTasks || onOpenWorkMap || onRequestRelease);
  const completed = Boolean(loop.completedAt);
  const steps = finishStepStates(open, hasHandoff, handoffVisited, completed);
  // MC-466: a conflict step seen on the way keeps its stages done (not skipped) while the tidy-up runs after it.
  const [resolved, setResolved] = useState(false);
  useEffect(() => { setResolved(false); }, [loop.id]);
  useEffect(() => { if (loop.mergeStep) setResolved(true); }, [loop.mergeStep]);
  const cleaning = Boolean(loop.cleaning);
  const track = mergeTrackStates(open ? loop.mergeStep : null, open && merging, cleaning && !open, resolved);
  const trackLine = !track ? null
    : !open ? t('loop.ui.merge.cleaning')
      : mergeNote ?? (merging ? t('loop.ui.merge.now.merging', { base }) : null);
  // MC-468: 루프 완료 pressed while the tidy-up still runs: it says it waits, and it cannot be pressed twice.
  const completing = Boolean(loop.completing);
  const closeLabel = completing ? (cleaning ? 'loop.ui.detail.closeLoopWaiting' : 'loop.ui.detail.closeLoopCompleting') : 'loop.ui.detail.closeLoop';
  const closeHelp = cleaning ? 'loop.ui.detail.closeLoopWaitingHelp' : 'loop.ui.detail.closeLoopHelp';
  const releaseFirst = steps.release === 'now' && onRequestRelease !== undefined;
  const words = open ? t('loop.ui.finish.open', { base })
    : review === 'merged' ? t('loop.ui.detail.merged', { sha: sanitizeDisplayText((loop.mergedCommit ?? '').slice(0, 8)) })
      : review === 'closed' ? t('loop.ui.detail.reviewClosed')
        : t(loop.bot ? 'loop.ui.finish.noChanges' : 'loop.ui.finish.inPlace');

  return (
    <footer className="loop-finish" data-testid="loop-detail-review" data-review={review ?? 'none'}>
      <div className="loop-finish-inner">
        <div className="loop-finish-words">
          {review !== null && review !== 'closed' && (
            <ol className="loop-finish-steps" aria-label={t('loop.ui.finish.steps')}>
              <li className={steps.merge} aria-current={steps.merge === 'now' ? 'step' : undefined}>
                {steps.merge === 'done' ? <Icon name="circle-check" size={14} weight={2.2} /> : <span className="loop-finish-number">1</span>}
                {t('loop.ui.finish.stepMerge')}
              </li>
              {steps.release !== null && (
                <li className={steps.release} aria-current={steps.release === 'now' ? 'step' : undefined}>
                  {steps.release === 'done' ? <Icon name="circle-check" size={14} weight={2.2} /> : <span className="loop-finish-number">2</span>}
                  {t('loop.ui.finish.stepRelease')}
                </li>
              )}
              <li className={steps.close} aria-current={steps.close === 'now' ? 'step' : undefined}>
                {steps.close === 'done' ? <Icon name="circle-check" size={14} weight={2.2} /> : <span className="loop-finish-number">{hasHandoff ? 3 : 2}</span>}
                {t('loop.ui.detail.closeLoop')}
              </li>
            </ol>
          )}
          {track && <MergeTrack loop={loop} states={track} line={trackLine} />}
          <p className="loop-finish-text">{words}</p>
          {!open && review === 'merged' && hasHandoff && (
            <p className="loop-finish-text" data-testid="loop-finish-merged-next">
              {knownBase ? t('loop.ui.finish.mergedNext', { base: knownBase }) : t('loop.ui.finish.mergedNextGeneric')}
            </p>
          )}
          {!open && (completed || onCloseLoop) && <p className="loop-finish-text" data-testid="loop-finish-close-note">{t(completed ? 'loop.ui.finish.completedNote' : 'loop.ui.finish.closeNote')}</p>}
          {open && mergeNote && !track && <p className="loop-finish-note" role="status" data-testid="loop-merge-note">{mergeNote}</p>}
          {!open && releaseNote && <p className="loop-finish-text" role="status" data-testid="loop-release-note">{releaseNote}</p>}
        </div>
        <div className="loop-finish-actions">
          {open && onDiscard && (
            <button type="button" className="loop-btn danger" data-testid="loop-discard" disabled={busy}
              title={t('loop.ui.action.discardHelp')} onClick={onDiscard}>
              {t('loop.ui.action.discard')}
            </button>
          )}
          {open && onOpenChecks && (
            <button type="button" className="loop-btn" data-testid="loop-open-checks" disabled={busy}
              title={t('loop.ui.finish.checksHelp')} onClick={onOpenChecks}>
              <Icon name="clipboard-check" size={14} weight={2} />
              <span>{t('loop.ui.finish.checks')}</span>
            </button>
          )}
          {open && onCreatePr && merges && (
            <button type="button" className="loop-btn" data-testid="loop-create-pr" disabled={busy || mergeBlocked}
              title={t('loop.ui.finish.createPrHelp', { base })} onClick={onCreatePr}>
              <Icon name="git-fork" size={14} weight={2} />
              <span>{t('loop.ui.finish.createPr')}</span>
            </button>
          )}
          {open && (
            <button type="button" className={merges ? 'loop-btn' : 'loop-btn primary'} data-testid="loop-detail-review-open" onClick={onViewPane}>
              {t('loop.ui.detail.reviewOpen')}
            </button>
          )}
          {merges && (
            <button type="button" className={onResolve ? 'loop-btn' : 'loop-btn primary'} data-testid="loop-merge" data-action={mergeAction}
              disabled={busy || mergeBlocked} title={t('loop.ui.detail.mergeHelp', { base })} onClick={onMerge}>
              <Icon name="git-merge" size={14} weight={2.2} />
              <span>{t(onResolve ? 'loop.ui.detail.mergeAgain' : mergeAction === 'commitMerge' ? 'loop.ui.detail.commitMerge' : 'loop.ui.detail.merge')}</span>
            </button>
          )}
          {open && onResolve && (
            <button type="button" className="loop-btn primary" data-testid="loop-resolve" disabled={busy}
              title={t('loop.ui.detail.resolveHelp', { base })} onClick={onResolve}>
              {t('loop.ui.detail.resolve')}
            </button>
          )}
          {!open && onOpenGit && (
            <button type="button" className="loop-btn" data-testid="loop-handoff-git" disabled={busy}
              title={t('loop.ui.finish.openGitHelp')} onClick={() => { setHandoffVisited(true); onOpenGit(); }}>
              <Icon name="git-branch" size={14} weight={2} />
              <span>{t('loop.ui.finish.openGit')}</span>
            </button>
          )}
          {!open && onOpenTasks && (
            <button type="button" className="loop-btn" data-testid="loop-handoff-tasks" disabled={busy}
              title={t('loop.ui.finish.openTasksHelp')} onClick={() => { setHandoffVisited(true); onOpenTasks(); }}>
              <Icon name="play" size={14} weight={2} />
              <span>{t('loop.ui.finish.openTasks')}</span>
            </button>
          )}
          {!open && onRequestRelease && (
            <button type="button" className={releaseFirst ? 'loop-btn primary' : 'loop-btn'} data-testid="loop-handoff-release" disabled={busy}
              title={t('loop.ui.finish.requestReleaseHelp')} onClick={() => { setHandoffVisited(true); onRequestRelease(); }}>
              <Icon name="package" size={14} weight={2} />
              <span>{t('loop.ui.finish.requestRelease')}</span>
            </button>
          )}
          {!open && onOpenWorkMap && (
            <button type="button" className="loop-btn" data-testid="loop-handoff-workmap" disabled={busy}
              title={t('loop.ui.finish.openWorkMapHelp')} onClick={() => { setHandoffVisited(true); onOpenWorkMap(); }}>
              <Icon name="map" size={14} weight={2} />
              <span>{t('loop.ui.finish.openWorkMap')}</span>
            </button>
          )}
          {!open && onCloseLoop && !completed && (
            <button type="button" className={releaseFirst ? 'loop-btn' : 'loop-btn primary'} data-testid="loop-close-loop"
              data-waiting={completing ? (cleaning ? 'cleaning' : 'completing') : undefined}
              disabled={busy || completing} aria-busy={completing || undefined}
              title={t(closeHelp)} onClick={onCloseLoop}>
              {completing ? <span className="loop-btn-spinner" aria-hidden="true" /> : <Icon name="circle-check" size={14} weight={2.2} />}
              <span>{t(closeLabel)}</span>
            </button>
          )}
        </div>
      </div>
    </footer>
  );
});
