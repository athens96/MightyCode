// Executive summary, KPI scorecard, verification matrix, and consolidated outcome blocks for the loop result report.
import { memo, useEffect, useMemo, useState } from 'react';
import { useServices } from '../app/context';
import { Markdown } from '../conversation/MarkdownView';
import { useReferenceClick, useReferenceKey } from '../conversation/referenceClick';
import { Icon, type IconName } from '../icons/Icon';
import { StepDiff } from '../mighty/ResultRollUp';
import { clockOf } from '../shell/reportRules';
import { StatusGlyph } from '../shell/parts';
import {
  criterionDetail, criterionTitle, formatDurationMs, formatMinutes, formatUsd, improveEndWords,
  improvementChip, improvementKey, improvementName, isFinished, iterationProgress, judgeName, meterFraction, sanitizeDisplayText, verdictChip,
  type LoopTone,
} from './model';
import {
  diffShare, formatSignedDelta, isLongGoal, splitFilePath,
  type AggregatedFile, type LoopReportSummary as ReportData,
} from './report';
import { LoopFinalReport } from './LoopFinish';
import { turnLabel } from './LoopRoundCard';
import type { LoopRoundsAnswer } from './rounds';
import type { CriterionStatus, LoopRecord } from './types';

const criterionMark: Record<CriterionStatus, string> = {
  passed: '✓',
  failed: '✗',
  pending: '◌',
};

const criterionRank: Record<CriterionStatus, number> = {
  failed: 0,
  pending: 1,
  passed: 2,
};

const heroIcons: Record<LoopTone, IconName> = {
  done: 'circle-check',
  err: 'circle-x',
  wait: 'circle-pause',
  stop: 'circle-stop',
  run: 'refresh-cw',
};

const AGGREGATED_FILES_LIMIT = 12;
const FILES_SEARCH_THRESHOLD = 10;

/** Micro proportional +/- diff bar shared by metric cards and file rows. */
export function DiffBar({ added, removed }: { added: number; removed: number }) {
  const { addPct, delPct } = diffShare(added, removed);
  if (addPct === 0 && delPct === 0) return null;
  return (
    <span className="loop-diff-bar" aria-hidden="true">
      {addPct > 0 && <span className="loop-diff-bar-add" style={{ width: `${addPct}%` }} />}
      {delPct > 0 && <span className="loop-diff-bar-del" style={{ width: `${delPct}%` }} />}
    </span>
  );
}

/** The verdict, what the loop is for and its context; MC-231: once it ended, the whole final report (what it did, what changed). */
export const LoopReportHero = memo(function LoopReportHero({
  loop,
  report,
  stopLabel,
  paneTitle,
  branch,
  rounds,
  onViewPane,
  onJumpToTurn,
}: {
  loop: LoopRecord;
  report: ReportData;
  stopLabel: string;
  paneTitle?: string;
  branch?: string;
  rounds: LoopRoundsAnswer | null;
  onViewPane: () => void;
  onJumpToTurn: (turnKey: string) => void;
}) {
  const { t } = useServices();
  const [goalExpanded, setGoalExpanded] = useState(false);
  useEffect(() => { setGoalExpanded(false); }, [loop.id]);

  const finished = isFinished(loop);
  const longGoal = isLongGoal(loop.goal);
  const startClock = clockOf(loop.startedAt);
  const endClock = loop.finishedAt ? clockOf(loop.finishedAt) : '';
  const showReasonChip = Boolean(stopLabel) && !(loop.state === 'passed' && loop.stopReason === 'passed' && !loop.pauseReason);

  return (
    <section className={'loop-report-hero tone-' + report.tone + (finished ? ' final' : '')} data-testid="loop-report-hero">
      <div className="loop-report-hero-head">
        <span className={'loop-report-hero-icon tone-' + report.tone} aria-hidden="true">
          {loop.state === 'running'
            ? <StatusGlyph tone="run" size={18} />
            : <Icon name={heroIcons[report.tone]} size={18} weight={2} />}
        </span>
        <div className="loop-report-hero-titles">
          {finished && <span className="loop-final-title" data-testid="loop-final-title">{t('loop.ui.final.title')}</span>}
          <div className="loop-report-hero-line">
            <h3 className="loop-report-headline" data-testid="loop-report-headline">{t(report.headlineKey)}</h3>
            {showReasonChip && (
              <span className={'loop-state-chip tone-' + report.tone} data-testid="loop-report-reason">{stopLabel}</span>
            )}
          </div>
          <div className="loop-detail-meta">
            {paneTitle && (
              <button type="button" className="loop-meta-pill interactive" data-testid="loop-detail-pane" onClick={onViewPane}>
                <Icon name={loop.bot ? 'bot' : 'monitor'} size={12} weight={1.9} />
                <span>{loop.bot ? t('loop.ui.detail.bot', { bot: loop.bot }) : t('loop.ui.detail.pane', { pane: paneTitle })}</span>
              </button>
            )}
            {loop.bot && branch && (
              <span className="loop-meta-pill mono" data-testid="loop-detail-branch">
                <Icon name="git-branch" size={11} weight={2} />
                <span>{t('loop.ui.detail.branch', { branch: sanitizeDisplayText(branch) })}</span>
              </span>
            )}
            {loop.baseCommit && (
              <span className="loop-meta-pill mono">{t('loop.ui.detail.baseCommit', { sha: loop.baseCommit.slice(0, 7) })}</span>
            )}
            {startClock && (
              <span className="loop-meta-pill">
                <Icon name="clock" size={11} weight={1.9} />
                <span>{endClock ? `${startClock} → ${endClock}` : t('loop.ui.timeline.started', { at: startClock })}</span>
              </span>
            )}
          </div>
        </div>
      </div>

      {loop.goal.trim().length > 0 && (
        <div className={finished ? 'loop-final-part' : 'loop-report-goal-box'}>
          {finished
            ? <h4 className="loop-final-label">{t('loop.ui.final.goal')}</h4>
            : <span className="loop-report-goal-label">{t('loop.ui.report.goalLabel')}</span>}
          <p className={'loop-detail-goal' + (longGoal && !goalExpanded ? ' clamped' : '')} data-testid="loop-detail-goal">
            {loop.goal}
          </p>
          {longGoal && (
            <button
              type="button"
              className="link-button loop-report-goal-toggle"
              data-testid="loop-goal-toggle"
              aria-expanded={goalExpanded}
              onClick={() => setGoalExpanded((open) => !open)}
            >
              {t(goalExpanded ? 'loop.ui.report.goalLess' : 'loop.ui.report.goalMore')}
            </button>
          )}
        </div>
      )}

      {finished && <LoopFinalReport loop={loop} report={report} rounds={rounds} onJumpToTurn={onJumpToTurn} />}
    </section>
  );
});

/** Responsive KPI scorecard tiles: criteria pass rate, net code changes, iterations, time, cost, guard & test delta. */
export const LoopMetricCards = memo(function LoopMetricCards({
  loop,
  report,
  elapsed,
  long,
}: {
  loop: LoopRecord;
  report: ReportData;
  elapsed: number;
  long: boolean;
}) {
  const { t } = useServices();
  const { current, max } = iterationProgress(loop);
  const iterShare = meterFraction(current, max);
  const { criteria, changes, guard, improvements } = report;

  const criteriaTone = criteria.failed > 0 ? 'err' : criteria.total > 0 && criteria.passed === criteria.total ? 'done' : 'run';
  const passPct = criteria.total > 0 ? Math.round((criteria.passed / criteria.total) * 100) : 0;
  const failPct = criteria.total > 0 ? Math.min(100 - passPct, Math.round((criteria.failed / criteria.total) * 100)) : 0;

  return (
    <div className="loop-detail-stats" data-testid="loop-metric-cards">
      <div className="loop-stat-card" data-testid="loop-stat-criteria">
        <span className="loop-stat-label">{t('loop.ui.report.metric.criteria')}</span>
        <div className="loop-stat-value">
          <span className={'loop-stat-figure tone-text-' + criteriaTone}>{criteria.passed} / {criteria.total}</span>
        </div>
        <span className="loop-meter loop-meter-split" aria-hidden="true">
          {passPct > 0 && <span className="loop-meter-fill tone-done" style={{ width: `${passPct}%` }} />}
          {failPct > 0 && <span className="loop-meter-fill tone-err" style={{ width: `${failPct}%` }} />}
        </span>
        <span className="loop-stat-sub">
          {criteria.failed > 0
            ? t('loop.ui.report.metric.criteriaFailed', { count: criteria.failed })
            : criteria.newTestAdded
              ? t('loop.ui.report.newTestAdded', { count: criteria.newTestCount })
              : t('loop.ui.report.metric.criteriaPassed', { passed: criteria.passed, total: criteria.total })}
        </span>
      </div>

      <div className="loop-stat-card" data-testid="loop-stat-changes">
        <span className="loop-stat-label">{t('loop.ui.report.metric.changes')}</span>
        <div className="loop-stat-value">
          <span className="loop-stat-figure">
            {changes.files > 0
              ? t('loop.ui.report.metric.filesCount', { count: changes.files })
              : t('loop.ui.report.metric.noChanges')}
          </span>
        </div>
        {changes.files > 0 && <DiffBar added={changes.added} removed={changes.removed} />}
        <span className="loop-stat-sub mono">
          {changes.files > 0 || changes.added > 0 || changes.removed > 0 ? (
            <>
              <span className="loop-diff-add">+{changes.added}</span>{' '}
              <span className="loop-diff-del">−{changes.removed}</span>
            </>
          ) : '—'}
        </span>
      </div>

      <div className="loop-stat-card" data-testid="loop-stat-iterations">
        <span className="loop-stat-label">{t('loop.ui.stat.iterations')}</span>
        <div className="loop-stat-value">
          <span className="loop-stat-figure">{current} / {max}</span>
        </div>
        <span className={'loop-meter' + (loop.state === 'passed' ? ' done' : loop.state === 'failed' ? ' err' : '')} aria-hidden="true">
          <span className="loop-meter-fill" style={{ width: `${Math.round(iterShare * 100)}%` }} />
        </span>
        <span className="loop-stat-sub">
          {improvements.total > 0
            ? t('loop.ui.report.metric.improveKept', { kept: improvements.kept, total: improvements.total })
            : t('loop.ui.report.turnsCount', { count: report.turns.length })}
        </span>
      </div>

      <div className="loop-stat-card" data-testid="loop-stat-elapsed">
        <span className="loop-stat-label">{t('loop.ui.stat.elapsed')}</span>
        <div className="loop-stat-value">
          <span className={'loop-stat-figure' + (long ? ' tone-text-wait' : '')} data-testid="loop-elapsed">
            {formatMinutes(elapsed, t)}
          </span>
        </div>
        <span className="loop-stat-sub mono">{t('loop.ui.stat.cost')} · {formatUsd(loop.costUsd)}</span>
      </div>

      {/* The web client's loop from an app that tells no guard has none (MC-522): no card rather than a clean one. */}
      {loop.guard && <div className="loop-stat-card" data-testid="loop-stat-guard">
        <span className="loop-stat-label">{t('loop.ui.stat.guard')}</span>
        <div className="loop-stat-value">
          <span
            className={'loop-stat-figure ' + (!guard.available || guard.flagCount > 0 ? 'tone-text-wait' : 'tone-text-done')}
            data-testid="loop-guard-summary"
          >
            {!guard.available
              ? t(guard.unavailableReason === 'noGit' ? 'loop.ui.guard.unavailableNoGit' : 'loop.ui.guard.unavailable')
              : guard.flagCount === 0
                ? t('loop.ui.guard.clean')
                : t('loop.ui.guard.flagCount', { count: guard.flagCount })}
          </span>
        </div>
        {(guard.hasTestCounts || guard.available) && (
          <span className="loop-stat-sub" data-testid="loop-guard-tests">
            {guard.hasTestCounts
              ? t('loop.ui.report.metric.testsDelta', {
                  start: guard.testsAtStart,
                  now: guard.testsNow,
                  delta: formatSignedDelta(guard.testsDelta),
                })
              : t('loop.ui.guard.protectedFiles', { count: guard.protectedFiles })}
          </span>
        )}
      </div>}
    </div>
  );
});

/** Structured verification scorecard showing each criterion's status, command, inline evidence, and duration. */
export const LoopCriteriaCard = memo(function LoopCriteriaCard({
  loop,
  report,
  checking,
}: {
  loop: LoopRecord;
  report: ReportData;
  checking: boolean;
}) {
  const { t } = useServices();
  const baselinePassed = useMemo(() => new Set(loop.baseline?.passed ?? []), [loop.baseline?.passed]);
  // Surface failing and pending checks first while preserving original order within each status group.
  const orderedCriteria = useMemo(
    () =>
      [...loop.criteria].sort(
        (a, b) => (criterionRank[a.status] ?? 1) - (criterionRank[b.status] ?? 1),
      ),
    [loop.criteria],
  );
  if (checking && !loop.requireNewTest) return null;
  if (loop.criteria.length === 0 && !loop.requireNewTest) return null;
  const { criteria, flakyCriteriaIds } = report;
  const passPct = criteria.total > 0 ? Math.round((criteria.passed / criteria.total) * 100) : 0;
  const failPct = criteria.total > 0 ? Math.min(100 - passPct, Math.round((criteria.failed / criteria.total) * 100)) : 0;
  const chipTone = criteria.failed > 0 ? 'err' : criteria.total > 0 && criteria.passed === criteria.total ? 'done' : 'run';

  return (
    <section className="loop-report-card loop-criteria-card" data-testid="loop-criteria">
      <div className="loop-report-card-head">
        <Icon name="clipboard-check" size={14} weight={1.9} className="loop-report-card-icon" />
        <h3 className="loop-report-card-title">{t('loop.ui.report.criteriaTitle')}</h3>
        <span className="spacer" />
        {!checking && criteria.total > 0 && (
          <>
            <span className="loop-meter loop-meter-split loop-criteria-meter" aria-hidden="true">
              {passPct > 0 && <span className="loop-meter-fill tone-done" style={{ width: `${passPct}%` }} />}
              {failPct > 0 && <span className="loop-meter-fill tone-err" style={{ width: `${failPct}%` }} />}
            </span>
            <span className={'loop-state-chip tone-' + chipTone}>
              {t('loop.ui.report.metric.criteriaPassed', { passed: criteria.passed, total: criteria.total })}
            </span>
          </>
        )}
      </div>

      <ul className="loop-criteria-list" aria-label={t('loop.ui.criteria.label')}>
        {!checking && orderedCriteria.map((c) => {
          const ev = c.evidence;
          const dur = formatDurationMs(ev?.durationMs);
          const detail = criterionDetail(c, t);
          const passedAtStart = baselinePassed.has(c.id);
          const isFlaky = flakyCriteriaIds.has(c.id);
          const tip = [
            criterionTitle(c),
            detail,
            passedAtStart ? t('loop.ui.criteria.passedAtStart') : '',
            ev?.summary ?? '',
            dur ?? '',
          ].filter(Boolean).join('\n');

          return (
            <li key={c.id} className={'loop-criterion-row status-' + c.status} data-testid="loop-criterion-chip" title={tip}>
              <span className={'loop-criterion-mark status-' + c.status} aria-hidden="true">
                {criterionMark[c.status] ?? '◌'}
              </span>
              <div className="loop-criterion-main">
                <div className="loop-criterion-title-line">
                  <span className="loop-criterion-name">{criterionTitle(c)}</span>
                  {passedAtStart && (
                    <span className="loop-criterion-tag">{t('loop.ui.criteria.passedAtStart')}</span>
                  )}
                  {isFlaky && (
                    <span className="loop-criterion-tag flaky">{t('loop.ui.iteration.flaky', { count: 1 })}</span>
                  )}
                  {/^area\d+$/.test(c.id) && (
                    <span className="loop-criterion-tag" title={t('loop.ui.criteria.areaTip')}>{t('loop.ui.criteria.area')}</span>
                  )}
                </div>
                {detail && <span className="loop-criterion-cmd mono">{detail}</span>}
              </div>
              <div className="loop-criterion-aside">
                {ev?.summary && (
                  <span className={'loop-criterion-evidence status-' + c.status} title={ev.summary}>
                    {ev.summary}
                  </span>
                )}
                {dur && <span className="loop-criterion-dur mono">{dur}</span>}
              </div>
            </li>
          );
        })}

        {loop.requireNewTest && (
          <li
            className={'loop-criterion-row ' + (criteria.newTestAdded ? 'status-passed' : 'status-pending')}
            data-testid="loop-criterion-new-test"
            title={t('loop.ui.criteria.needsNewTestHelp')}
          >
            <span className={'loop-criterion-mark ' + (criteria.newTestAdded ? 'status-passed' : 'status-pending')} aria-hidden="true">
              {criteria.newTestAdded ? '✓' : '＋'}
            </span>
            <div className="loop-criterion-main">
              <span className="loop-criterion-name">
                {criteria.newTestAdded
                  ? t('loop.ui.report.newTestAdded', { count: criteria.newTestCount })
                  : t('loop.ui.criteria.needsNewTest')}
              </span>
              <span className="loop-criterion-cmd">{t('loop.ui.criteria.needsNewTestHelp')}</span>
            </div>
          </li>
        )}
      </ul>
    </section>
  );
});

/** Consolidated final report: latest kept conclusion, judge verdict, improvement lens ledger, and deduplicated changed files. */
export const LoopOutcomeSummary = memo(function LoopOutcomeSummary({
  loop,
  report,
  onJumpToTurn,
}: {
  loop: LoopRecord;
  report: ReportData;
  onJumpToTurn: (turnKey: string) => void;
}) {
  const { t } = useServices();
  const [judgeExpanded, setJudgeExpanded] = useState(false);
  useEffect(() => { setJudgeExpanded(false); }, [loop.id, report.latestJudgement?.judgement.at]);
  const judgeWaiting = Boolean(loop.judge && !report.latestJudgement);
  // MC-231: a finished loop's conclusion is in its final report, at the top.
  const conclusion = isFinished(loop) ? null : report.conclusion;
  const hasAny = Boolean(
    conclusion ||
    report.latestJudgement ||
    judgeWaiting ||
    report.improvements.total > 0 ||
    loop.improveEnd ||
    report.changes.uniqueFiles.length > 0,
  );
  if (!hasAny) return null;

  return (
    <section className="loop-report-outcome" data-testid="loop-report-summary" aria-label={t('loop.ui.report.summaryTitle')}>
      {conclusion && (
        <ConclusionCard loop={loop} conclusion={conclusion} onJumpToTurn={onJumpToTurn} />
      )}

      {(report.latestJudgement || judgeWaiting || report.improvements.total > 0 || loop.improveEnd) && (
        <div className="loop-report-insights">
          {(report.latestJudgement || judgeWaiting) && (
            <article className="loop-report-card loop-report-judge" data-testid="loop-report-judge">
              <div className="loop-report-card-head">
                <Icon name="badge-check" size={14} weight={1.9} className="loop-report-card-icon" />
                <h3 className="loop-report-card-title">{t('loop.ui.judge.title')}</h3>
                {report.l5Verified && (
                  <span className="loop-state-chip tone-pass" data-testid="loop-judge-l5-badge">
                    {t('loop.ui.judge.levelL5')}
                  </span>
                )}
                <span className="spacer" />
                {report.latestJudgement && report.latestJudgement.totalCount > 1 && (
                  <span className="loop-iteration-meta">{t('loop.ui.report.judgeCount', { count: report.latestJudgement.totalCount })}</span>
                )}
              </div>
              {report.latestJudgement ? (() => {
                const j = report.latestJudgement.judgement;
                const verdict = verdictChip(j, t);
                const longReason = j.reason.length > 360 || j.reason.split('\n').length > 6;
                return (
                  <div className="loop-report-judge-body">
                    <div className="loop-iteration-head">
                      <span className={'loop-dot tone-' + verdict.tone} aria-hidden="true" />
                      <span className={'loop-state-chip tone-' + verdict.tone}>{verdict.label}</span>
                      {j.agent && <span className="loop-iteration-kind">{[judgeName(j.agent), j.model].filter(Boolean).join(' · ')}</span>}
                      {j.sameAgent && <span className="loop-iteration-meta">{t('loop.ui.judge.sameAgent')}</span>}
                      <span className="spacer" />
                      <span className="loop-iteration-meta">{clockOf(j.at) || j.at}</span>
                    </div>
                    {j.reason && (() => {
                      const safeReason = sanitizeDisplayText(j.reason);
                      return (
                        <>
                          <div className={longReason && !judgeExpanded ? 'loop-round-answer-cut' : undefined}>
                            <p className="loop-judgement-reason">{safeReason}</p>
                          </div>
                          {longReason && (
                            <button
                              type="button"
                              className="link-button"
                              data-testid="loop-judge-toggle"
                              aria-expanded={judgeExpanded}
                              onClick={() => setJudgeExpanded((open) => !open)}
                            >
                              {t(judgeExpanded ? 'loop.ui.round.fewer' : 'loop.ui.round.wholeAnswer')}
                            </button>
                          )}
                        </>
                      );
                    })()}
                  </div>
                );
              })() : (
                <p className="loop-after-empty">{t('loop.ui.judge.title')} · {t('loop.ui.judge.waiting')}</p>
              )}
            </article>
          )}

          {(report.improvements.total > 0 || loop.improveEnd) && (
            <article className="loop-report-card loop-report-lenses" data-testid="loop-report-lenses">
              <div className="loop-report-card-head">
                <Icon name="sparkles" size={14} weight={1.9} className="loop-report-card-icon" />
                <h3 className="loop-report-card-title">{t('loop.ui.improve.title')}</h3>
                <span className="spacer" />
                {report.improvements.total > 0 && (
                  <span className="loop-iteration-meta">
                    {t('loop.ui.report.metric.improveKept', { kept: report.improvements.kept, total: report.improvements.total })}
                  </span>
                )}
              </div>
              {report.improvements.total > 0 && (
                <div className="loop-lens-pills">
                  {report.improvements.items.map((item) => {
                    const chip = improvementChip(item, t);
                    const key = improvementKey(item);
                    return (
                      <button
                        key={key}
                        type="button"
                        className={'loop-lens-pill tone-' + chip.tone}
                        data-testid="loop-report-lens"
                        onClick={() => onJumpToTurn(key)}
                      >
                        <span className={'loop-dot tone-' + chip.tone} aria-hidden="true" />
                        <span className="loop-lens-pill-name">{improvementName(loop, item, t)}</span>
                        <span className={'loop-state-chip tone-' + chip.tone}>{chip.label}</span>
                        {item.changedFiles > 0 && (
                          <span className="loop-lens-pill-diff mono">
                            <span className="loop-diff-add">+{item.added}</span>{' '}
                            <span className="loop-diff-del">−{item.removed}</span>
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              )}
              {report.improvements.keptNotes.length > 0 && (
                <ul className="loop-lens-notes" data-testid="loop-report-lens-notes">
                  {report.improvements.keptNotes.map((note) => {
                    const safeSummary = sanitizeDisplayText(note.summary);
                    return (
                      <li key={note.turn.key} className="loop-lens-note">
                        <button type="button" className="link-button loop-lens-note-link" onClick={() => onJumpToTurn(note.turn.key)}>
                          {turnLabel(note.turn, loop, t).name}
                        </button>
                        <span className="loop-lens-note-text" title={safeSummary}>{safeSummary}</span>
                      </li>
                    );
                  })}
                </ul>
              )}
              {loop.improveEnd && (
                <p className="loop-after-empty" data-testid="loop-improve-end">
                  {t('loop.ui.improve.title')} · {improveEndWords(loop.improveEnd, t)}
                </p>
              )}
            </article>
          )}
        </div>
      )}

      {report.changes.uniqueFiles.length > 0 && (
        <AggregatedFilesCard
          paneId={loop.paneId}
          files={report.changes.uniqueFiles}
          extraUnlisted={report.changes.extraUnlisted}
          added={report.changes.added}
          removed={report.changes.removed}
        />
      )}
    </section>
  );
});

function ConclusionCard({
  loop,
  conclusion,
  onJumpToTurn,
}: {
  loop: LoopRecord;
  conclusion: NonNullable<ReportData['conclusion']>;
  onJumpToTurn: (turnKey: string) => void;
}) {
  const { t } = useServices();
  const [expanded, setExpanded] = useState(false);
  const onReferenceClick = useReferenceClick();
  const onReferenceKey = useReferenceKey();
  const label = turnLabel(conclusion.turn, loop, t);
  const isLong = conclusion.answer.length > 900 || conclusion.answer.split('\n').length > 14;

  return (
    <article className="loop-report-card loop-report-conclusion" data-testid="loop-report-conclusion">
      <div className="loop-report-card-head">
        <Icon name="notebook-text" size={14} weight={1.9} className="loop-report-card-icon" />
        <h3 className="loop-report-card-title">{t('loop.ui.report.conclusionTitle')}</h3>
        <span className="loop-iteration-kind">{label.name} · {label.kind}</span>
        <span className="spacer" />
        <button type="button" className="link-button" onClick={() => onJumpToTurn(conclusion.turn.key)}>
          {t('loop.ui.report.fromTurn', { name: label.name })} →
        </button>
      </div>
      <div className="loop-round-answer" onClick={onReferenceClick} onKeyDown={onReferenceKey}>
        <div className={isLong && !expanded ? 'loop-round-answer-cut' : undefined}>
          <Markdown text={conclusion.answer} />
        </div>
        {isLong && (
          <button
            type="button"
            className="link-button"
            aria-expanded={expanded}
            onClick={() => setExpanded((v) => !v)}
          >
            {t(expanded ? 'loop.ui.round.fewer' : 'loop.ui.round.wholeAnswer')}
          </button>
        )}
      </div>
    </article>
  );
}

function AggregatedFilesCard({
  paneId,
  files,
  extraUnlisted,
  added,
  removed,
}: {
  paneId: string;
  files: readonly AggregatedFile[];
  extraUnlisted: number;
  added: number;
  removed: number;
}) {
  const { t } = useServices();
  const [query, setQuery] = useState('');
  const [showAll, setShowAll] = useState(false);
  const [showingPath, setShowingPath] = useState<string | null>(null);

  useEffect(() => {
    setShowingPath((prev) => (prev && files.some((f) => f.path === prev) ? prev : null));
  }, [files]);

  const indexedFiles = useMemo(
    () =>
      files.map((file) => ({
        file,
        pathLower: file.path.toLowerCase(),
        oldPathLower: file.oldPath?.toLowerCase() ?? '',
        parts: splitFilePath(file.path),
      })),
    [files],
  );

  const searchVisible = files.length > FILES_SEARCH_THRESHOLD;
  const activeQuery = searchVisible ? query.trim().toLowerCase() : '';

  const filtered = useMemo(() => {
    if (!activeQuery) return indexedFiles;
    return indexedFiles.filter((entry) => entry.pathLower.includes(activeQuery) || entry.oldPathLower.includes(activeQuery));
  }, [indexedFiles, activeQuery]);

  const shown = showAll || activeQuery !== '' ? filtered : filtered.slice(0, AGGREGATED_FILES_LIMIT);
  const totalCount = files.length + extraUnlisted;

  return (
    <article className="loop-report-card loop-report-files" data-testid="loop-report-files">
      <div className="loop-report-card-head">
        <Icon name="files" size={14} weight={1.9} className="loop-report-card-icon" />
        <h3 className="loop-report-card-title">{t('loop.ui.report.filesTitle')}</h3>
        <span className="loop-iteration-kind mono">{totalCount}</span>
        <span className="loop-iteration-meta">{t('loop.ui.report.filesKeptNote')}</span>
        <span className="spacer" />
        <DiffBar added={added} removed={removed} />
        <span className="loop-iteration-meta mono">
          <span className="loop-diff-add">+{added}</span>{' '}
          <span className="loop-diff-del">−{removed}</span>
        </span>
      </div>

      {searchVisible && (
        <div className="loop-report-files-search">
          <Icon name="search" size={12} weight={2} />
          <input
            type="search"
            value={query}
            placeholder={t('loop.ui.report.filesSearch')}
            aria-label={t('loop.ui.report.filesSearch')}
            data-testid="loop-report-files-search"
            onChange={(event) => setQuery(event.target.value)}
          />
        </div>
      )}

      {shown.length === 0 ? (
        <p className="loop-after-empty">{t('loop.ui.report.filesNoMatch')}</p>
      ) : (
        <ul className="loop-round-files">
          {shown.map(({ file, parts: { dir, name } }) => {
            const readable = file.diffSpan !== 'none' && Boolean(file.base && file.tree);
            const isOpen = showingPath === file.path;
            const multiTurn = file.turnKeys.length > 1;
            const diffTitle = [
              readable ? t(isOpen ? 'graph.rollUp.hideDiff' : 'graph.rollUp.showDiff') : '',
              multiTurn ? t('loop.ui.report.fileMultiTurnHelp', { count: file.turnKeys.length }) : '',
              file.diffSpan === 'latestOnly' ? t('loop.ui.report.diffLatestOnly') : '',
            ].filter(Boolean).join('\n');
            return (
              <li key={file.path}>
                <button
                  type="button"
                  className={'loop-round-file' + (isOpen ? ' open' : '')}
                  data-testid="loop-report-file"
                  data-diff-span={file.diffSpan}
                  disabled={!readable}
                  aria-expanded={readable ? isOpen : undefined}
                  title={diffTitle || undefined}
                  onClick={() => setShowingPath(isOpen ? null : file.path)}
                >
                  <span className={'loop-round-file-status status-' + file.status}>{file.status}</span>
                  <span className="loop-round-file-path mono" title={file.status === 'R' && file.oldPath ? sanitizeDisplayText(file.oldPath) + ' → ' + sanitizeDisplayText(file.path) : sanitizeDisplayText(file.path)}>
                    {file.status === 'R' && file.oldPath ? (
                      <>
                        <span className="loop-file-dir">{sanitizeDisplayText(file.oldPath)} → </span>
                        <span className="loop-file-name">{sanitizeDisplayText(file.path)}</span>
                      </>
                    ) : (
                      <>
                        {dir && <span className="loop-file-dir">{sanitizeDisplayText(dir)}</span>}
                        <span className="loop-file-name">{sanitizeDisplayText(name)}</span>
                      </>
                    )}
                  </span>
                  {multiTurn && (
                    <span className="loop-file-turns" data-testid="loop-report-file-turns">
                      {t('loop.ui.report.fileTurns', { count: file.turnKeys.length })}
                    </span>
                  )}
                  {file.added !== undefined && file.removed !== undefined && (
                    <DiffBar added={file.added} removed={file.removed} />
                  )}
                  {file.added !== undefined && <span className="loop-diff-add">+{file.added}</span>}
                  {file.removed !== undefined && <span className="loop-diff-del">−{file.removed}</span>}
                </button>
                {isOpen && readable && (
                  <>
                    {file.diffSpan === 'latestOnly' && (
                      <div className="loop-diff-partial-note" data-testid="loop-report-diff-partial">
                        {t('loop.ui.report.diffLatestOnly')}
                      </div>
                    )}
                    <StepDiff
                      paneId={paneId}
                      section={{ base: file.base!, tree: file.tree! }}
                      file={file}
                      t={t}
                    />
                  </>
                )}
              </li>
            );
          })}
        </ul>
      )}

      {filtered.length > AGGREGATED_FILES_LIMIT && activeQuery === '' && (
        <button type="button" className="link-button" onClick={() => setShowAll((v) => !v)}>
          {showAll ? t('loop.ui.round.fewer') : t('loop.ui.round.moreFiles', { count: filtered.length - AGGREGATED_FILES_LIMIT })}
        </button>
      )}
      {extraUnlisted > 0 && (
        <span className="loop-after-empty">{t('loop.ui.round.filesNotListed', { count: extraUnlisted })}</span>
      )}
    </article>
  );
}
