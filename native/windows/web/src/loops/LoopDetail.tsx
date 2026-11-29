// MC-119: main-area loop detail view (mockup section A): header, stats, criteria chips (L1–L4), guard flags,
// and iteration timeline with 창에서 보기 revealing each iteration's runId in its pane.
import { useEffect, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { SidebarToggle } from '../dashboard/Dashboard';
import { Icon } from '../icons/Icon';
import { clockOf } from '../shell/reportRules';
import { closeLoopDetail } from './events';
import { LoopProgressCard } from './LoopProgressCard';
import {
  criterionDetail, criterionTitle, elapsedMinutes, failedCriterionLabel, formatDurationMs, formatMinutes,
  formatUsd, guardFlagWords, hasGuardFlags, improveEndWords, improvementChip, isFinished, iterationProgress, judgeName, lensWords, loopReview,
  meterFraction, pauseReasonWords, phaseWords, stateChip, stopReasonWords, verdictChip,
} from './model';
import type { CriterionStatus, IterationOutcome, LoopIteration, LoopRecord } from './types';
import './loops.css';

const criterionMark: Record<CriterionStatus, string> = {
  passed: '✓',
  failed: '✗',
  pending: '◌',
};

const outcomeTone: Record<IterationOutcome, 'run' | 'done' | 'err' | 'stop'> = {
  running: 'run',
  passed: 'done',
  failed: 'err',
  stopped: 'stop',
};

const outcomeKeys: Record<IterationOutcome, string> = {
  running: 'loop.ui.outcome.running',
  passed: 'loop.ui.outcome.passed',
  failed: 'loop.ui.outcome.failed',
  stopped: 'loop.ui.outcome.stopped',
};

export function LoopDetail({ loop }: { loop: LoopRecord }) {
  const { t, bridge, store } = useServices();
  const [busy, setBusy] = useState<'pause' | 'resume' | 'stop' | 'forget' | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const paneOpen = useStoreSelector((state) => state.snapshot?.sessions.some((s) => s.id === loop.paneId) ?? false);
  const paneTitle = useStoreSelector((state) => state.snapshot?.sessions.find((s) => s.id === loop.paneId)?.title);
  // MC-135: the loop's own bot works on a branch of its own worktree.
  const branch = useStoreSelector((state) => state.snapshot?.sessions.find((s) => s.id === loop.paneId)?.paneWorktree?.branch);

  // Refresh elapsed time while the loop is running.
  useEffect(() => {
    if (loop.state !== 'running') return;
    const timer = window.setInterval(() => setNow(Date.now()), 15_000);
    return () => window.clearInterval(timer);
  }, [loop.state]);

  // Clear stale action error when switching to another loop.
  useEffect(() => { setError(null); }, [loop.id]);

  const runAction = async (kind: 'pause' | 'resume' | 'stop' | 'forget', method: string) => {
    if (busy) return;
    setBusy(kind);
    setError(null);
    try {
      await bridge.call(method, { id: loop.id });
      if (kind === 'forget') closeLoopDetail();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(null);
    }
  };

  // Reveals `runId` in its pane the exact way the notices box (ReportBox.tsx) does.
  const viewInPane = (runId?: string | null) => {
    if (!store.getState().snapshot?.sessions.some((s) => s.id === loop.paneId)) {
      setError(t('loop.ui.paneGone'));
      return;
    }
    closeLoopDetail();
    store.dispatch({ kind: 'choose', paneId: loop.paneId });
    void bridge.call('selectSession', { id: loop.paneId }).catch(() => {});
    store.dispatch({ kind: 'aim', paneId: loop.paneId, ...(runId ? { runId } : {}) });
  };

  const review = loopReview(loop, paneOpen);
  const chip = stateChip(loop, t);
  const { current, max } = iterationProgress(loop);
  const iterShare = meterFraction(current, max);
  const elapsed = elapsedMinutes(loop.startedAt, loop.finishedAt, now);
  const finished = isFinished(loop);
  const guardFlags = loop.guard?.flags ?? [];
  const touched = loop.guard?.touched ?? [];
  const showGuardCard = hasGuardFlags(loop) || touched.length > 0;
  const phaseLabel = loop.state === 'running' ? phaseWords(loop.phase, t) : '';
  // MC-132: a loop that paused itself says why, where a finished one says its stop reason.
  const stopLabel = pauseReasonWords(loop, t) || stopReasonWords(loop.stopReason, t);
  const checking = loop.state === 'running' && (loop.progress?.checks?.length ?? 0) > 0;
  const improvements = [...(loop.improvements ?? [])].reverse();
  const judgements = [...(loop.judgements ?? [])].reverse();

  // Newest iteration first, matching the mockup's timeline.
  const timeline = [...loop.iterations].sort((a, b) => b.n - a.n);

  const kindLabel = (kind: LoopIteration['kind']) => {
    if (kind === 'build') return t('loop.ui.kind.build');
    if (kind === 'repair') return t('loop.ui.kind.repair');
    return kind;
  };

  const iterationDuration = (it: Pick<LoopIteration, 'startedAt' | 'finishedAt'> & { outcome: string }): string | null => {
    if (!it.startedAt) return null;
    const start = Date.parse(it.startedAt);
    const end = it.finishedAt ? Date.parse(it.finishedAt) : it.outcome === 'running' ? now : NaN;
    if (Number.isNaN(start) || Number.isNaN(end) || end < start) return null;
    return formatDurationMs(end - start);
  };

  return (
    <section className="loop-detail" data-testid="loop-detail" data-loop-id={loop.id}>
      <header className="loop-detail-header">
        <div className="loop-detail-title-row">
          <SidebarToggle />
          <span className={'loop-dot tone-' + chip.tone} aria-hidden="true" />
          <h2 className="loop-detail-title" title={loop.title}>{loop.title}</h2>
          <span className={'loop-state-chip tone-' + chip.tone} data-testid="loop-detail-state">
            {phaseLabel ? `${chip.label} · ${phaseLabel}` : chip.label}
          </span>
          <span className="spacer" />
          <div className="loop-detail-actions">
            {loop.state === 'running' && (
              <>
                {loop.pausing ? (
                  <button type="button" className="loop-btn primary" data-testid="loop-resume" disabled={busy !== null}
                    title={t('loop.ui.action.resumeHelp')} onClick={() => void runAction('resume', 'loopResume')}>
                    {t('loop.ui.action.resume')}
                  </button>
                ) : (
                  <button type="button" className="loop-btn" data-testid="loop-pause" disabled={busy !== null}
                    title={t('loop.ui.action.pauseHelp')} onClick={() => void runAction('pause', 'loopPause')}>
                    {t('loop.ui.action.pause')}
                  </button>
                )}
                <button type="button" className="loop-btn danger" data-testid="loop-stop" disabled={busy !== null}
                  title={t('loop.ui.action.stopHelp')} onClick={() => void runAction('stop', 'loopStop')}>
                  {t('loop.ui.action.stop')}
                </button>
              </>
            )}
            {loop.state === 'paused' && (
              <>
                <button type="button" className="loop-btn primary" data-testid="loop-resume" disabled={busy !== null}
                  title={t('loop.ui.action.resumeHelp')} onClick={() => void runAction('resume', 'loopResume')}>
                  {t('loop.ui.action.resume')}
                </button>
                <button type="button" className="loop-btn danger" data-testid="loop-stop" disabled={busy !== null}
                  title={t('loop.ui.action.stopHelp')} onClick={() => void runAction('stop', 'loopStop')}>
                  {t('loop.ui.action.stop')}
                </button>
              </>
            )}
            {finished && (
              <button type="button" className="loop-btn" data-testid="loop-forget" disabled={busy !== null}
                onClick={() => void runAction('forget', 'loopForget')}>
                {t('loop.ui.action.forget')}
              </button>
            )}
            <button type="button" className="loop-btn ghost" data-testid="loop-detail-close"
              title={t('loop.ui.action.closeDetail')} aria-label={t('loop.ui.action.closeDetail')} onClick={closeLoopDetail}>
              <Icon name="x" size={14} weight={2} />
            </button>
          </div>
        </div>

        <p className="loop-detail-goal" data-testid="loop-detail-goal">{loop.goal}</p>
        {review && (
          <div className="loop-detail-review" data-testid="loop-detail-review" data-review={review}>
            {review === 'merged' && <span className="loop-dot tone-done" aria-hidden="true" />}
            <span className="loop-detail-review-words">
              {review === 'open' ? t('loop.ui.detail.review')
                : review === 'merged' ? t('loop.ui.detail.merged', { sha: (loop.mergedCommit ?? '').slice(0, 8) })
                  : t('loop.ui.detail.reviewClosed')}
            </span>
            {review === 'open' && <button type="button" className="loop-btn primary" data-testid="loop-detail-review-open" onClick={() => viewInPane(null)}>{t('loop.ui.detail.reviewOpen')}</button>}
          </div>
        )}

        <div className="loop-detail-meta">
          {paneTitle && (
            <button type="button" className="link-button" data-testid="loop-detail-pane" onClick={() => viewInPane(null)}>
              {loop.bot ? t('loop.ui.detail.bot', { bot: loop.bot }) : t('loop.ui.detail.pane', { pane: paneTitle })}
            </button>
          )}
          {loop.bot && branch && <span className="mono" data-testid="loop-detail-branch">{t('loop.ui.detail.branch', { branch })}</span>}
          {loop.baseCommit && (
            <span className="mono">{t('loop.ui.detail.baseCommit', { sha: loop.baseCommit.slice(0, 7) })}</span>
          )}
          {stopLabel && (
            <span className={'loop-state-chip tone-' + chip.tone}>{stopLabel}</span>
          )}
        </div>

        {error && <div className="loop-detail-error" role="alert" data-testid="loop-detail-error">{error}</div>}

        <div className="loop-detail-stats">
          <div className="loop-stat">
            <span className="loop-stat-label">{t('loop.ui.stat.iterations')}</span>
            <div className="loop-stat-value">
              <span>{current} / {max}</span>
              <span className="loop-meter" aria-hidden="true">
                <span className="loop-meter-fill" style={{ width: `${Math.round(iterShare * 100)}%` }} />
              </span>
            </div>
          </div>
          <div className="loop-stat">
            <span className="loop-stat-label">{t('loop.ui.stat.cost')}</span>
            <div className="loop-stat-value">
              <span>{formatUsd(loop.costUsd)}</span>
            </div>
          </div>
          <div className="loop-stat">
            <span className="loop-stat-label">{t('loop.ui.stat.elapsed')}</span>
            <div className="loop-stat-value">
              <span>{formatMinutes(elapsed, t)} / {formatMinutes(loop.limits.maxMinutes, t)}</span>
            </div>
          </div>
          <div className="loop-stat">
            <span className="loop-stat-label">{t('loop.ui.stat.guard')}</span>
            <div className="loop-stat-value">
              <span className={loop.guard?.unavailable || guardFlags.length > 0 ? 'tone-text-wait' : 'tone-text-done'} data-testid="loop-guard-summary">
                {loop.guard?.unavailable
                  ? t(loop.guard.unavailableReason === 'noGit' ? 'loop.ui.guard.unavailableNoGit' : 'loop.ui.guard.unavailable')
                  : guardFlags.length === 0 ? t('loop.ui.guard.clean') : t('loop.ui.guard.flagCount', { count: guardFlags.length })}
              </span>
            </div>
          </div>
        </div>
      </header>

      <LoopProgressCard loop={loop} onOpenBot={() => viewInPane(null)} />

      {/* MC-141: while a round runs, its checks are above; what the chips know is the round before. */}
      {(!checking || loop.requireNewTest) && <div className="loop-criteria-bar" data-testid="loop-criteria">
        <span className="loop-criteria-label">{t('loop.ui.criteria.label')}</span>
        {!checking && loop.criteria.map((c) => {
          const ev = c.evidence;
          const dur = formatDurationMs(ev?.durationMs);
          // MC-130: the chip says the check in words; where it runs and what, on hover.
          const tip = [
            criterionTitle(c),
            criterionDetail(c, t),
            loop.baseline?.passed.includes(c.id) ? t('loop.ui.criteria.passedAtStart') : '',
            ev?.summary ?? '',
            dur ?? '',
          ].filter(Boolean).join('\n');
          return (
            <span key={c.id} className={'loop-criterion-chip status-' + c.status} data-testid="loop-criterion-chip" title={tip}>
              <span aria-hidden="true">{criterionMark[c.status] ?? '◌'}</span>
              <span>{criterionTitle(c)}</span>
              {c.status === 'failed' && ev?.summary && <span className="loop-criterion-evidence">· {ev.summary}</span>}
            </span>
          );
        })}
        {loop.requireNewTest && (
          <span className="loop-criterion-chip status-pending" data-testid="loop-criterion-new-test" title={t('loop.ui.criteria.needsNewTestHelp')}>
            <span aria-hidden="true">＋</span>
            <span>{t('loop.ui.criteria.needsNewTest')}</span>
          </span>
        )}
      </div>}

      <div className="loop-detail-body">
        {showGuardCard && (
          <article className="loop-guard-card" data-testid="loop-guard-card">
            <div className="loop-guard-head">
              <span className="loop-dot tone-wait" aria-hidden="true" />
              <span>{t('loop.ui.guard.title')}</span>
              <span className="spacer" />
              <span className="loop-state-chip tone-wait">{t('loop.ui.guard.flagCount', { count: Math.max(guardFlags.length, touched.length > 0 ? 1 : 0) })}</span>
            </div>
            {guardFlags.length > 0 && (
              <div className="loop-guard-flags">
                {guardFlags.map((flag) => (
                  <span key={flag} className="loop-state-chip tone-wait" data-testid="loop-guard-flag">{guardFlagWords(flag, t)}</span>
                ))}
              </div>
            )}
            <div className="loop-guard-meta">
              <span>{t('loop.ui.guard.protectedFiles', { count: loop.guard.protectedFiles })}</span>
              <span>{t('loop.ui.guard.tests', { start: loop.guard.testsAtStart, now: loop.guard.testsNow })}</span>
              {loop.guard.skipsAdded > 0 && <span>{t('loop.ui.guard.skips', { count: loop.guard.skipsAdded })}</span>}
            </div>
            {touched.length > 0 && (
              <div className="loop-guard-touched">
                <span>{t('loop.ui.guard.touched')}:</span>
                {touched.map((file) => <span key={file} className="loop-guard-path">{file}</span>)}
              </div>
            )}
          </article>
        )}

        {loop.judge && (
          <section className="loop-after" data-testid="loop-judgements">
            <h3 className="loop-after-title">{t('loop.ui.judge.title')}</h3>
            {judgements.length === 0 && <p className="loop-after-empty">{t('loop.ui.judge.waiting')}</p>}
            {judgements.map((j, index) => {
              const verdict = verdictChip(j, t);
              return (
                <article key={j.at + String(index)} className="loop-iteration" data-testid="loop-judgement">
                  <div className="loop-iteration-head">
                    <span className={'loop-dot tone-' + verdict.tone} aria-hidden="true" />
                    <span className={'loop-state-chip tone-' + verdict.tone}>{verdict.label}</span>
                    {j.agent && <span className="loop-iteration-kind">{[judgeName(j.agent), j.model].filter(Boolean).join(' · ')}</span>}
                    {j.sameAgent && <span className="loop-iteration-meta">{t('loop.ui.judge.sameAgent')}</span>}
                    <span className="spacer" />
                    <span className="loop-iteration-meta">{clockOf(j.at) || j.at}</span>
                  </div>
                  {j.reason && <p className="loop-judgement-reason">{j.reason}</p>}
                </article>
              );
            })}
          </section>
        )}

        {improvements.length > 0 && (
          <section className="loop-after" data-testid="loop-improvements">
            <h3 className="loop-after-title">
              {t('loop.ui.improve.title')}
              {loop.improveEnd && <span className="loop-iteration-meta">{improveEndWords(loop.improveEnd, t)}</span>}
            </h3>
            {improvements.map((it) => {
              const outcome = improvementChip(it, t);
              const dur = iterationDuration(it);
              const why = [...(it.failed ?? []).map((id) => failedCriterionLabel(id, loop.criteria)), ...(it.flags ?? []).map((f) => guardFlagWords(f, t))];
              return (
                <article key={`${it.round}-${it.lens}-${it.startedAt}`} className={'loop-iteration' + (it.outcome === 'running' ? ' current' : '')} data-testid="loop-improvement">
                  <div className="loop-iteration-head">
                    <span className={'loop-dot tone-' + outcome.tone} aria-hidden="true" />
                    <span className="loop-iteration-n">{lensWords(it.lens, t)}</span>
                    <span className="loop-iteration-kind">{t('loop.ui.improve.round', { n: it.round })}</span>
                    <span className={'loop-state-chip tone-' + outcome.tone}>{outcome.label}</span>
                    {dur && <span className="loop-iteration-meta">{dur}</span>}
                    <span className="loop-iteration-meta mono">{formatUsd(it.costUsd)}</span>
                    <span className="spacer" />
                    {it.runId && (
                      <button type="button" className="link-button" onClick={() => viewInPane(it.runId)}>
                        {t('loop.ui.action.viewInPane')} →
                      </button>
                    )}
                  </div>
                  {(it.changedFiles > 0 || why.length > 0) && (
                    <div className="loop-iteration-body">
                      {it.changedFiles > 0 && (
                        <>
                          <span>{t('loop.ui.iteration.changedFiles', { count: it.changedFiles })}</span>
                          <span className="loop-diff-add">+{it.added}</span>
                          <span className="loop-diff-del">−{it.removed}</span>
                        </>
                      )}
                      {why.map((label) => <span key={label} className="loop-criterion-chip status-failed">✗ {label}</span>)}
                    </div>
                  )}
                </article>
              );
            })}
          </section>
        )}
        {improvements.length === 0 && loop.improveEnd && (
          <p className="loop-after-empty" data-testid="loop-improve-end">{t('loop.ui.improve.title')} · {improveEndWords(loop.improveEnd, t)}</p>
        )}

        {timeline.length === 0 ? (
          <div className="loop-timeline-empty">{t('loop.ui.timeline.empty')}</div>
        ) : (
          timeline.map((it) => {
            const tone = outcomeTone[it.outcome] ?? 'stop';
            const dur = iterationDuration(it);
            return (
              <article key={it.n} className={'loop-iteration' + (it.outcome === 'running' ? ' current' : '')} data-testid="loop-iteration">
                <div className="loop-iteration-head">
                  <span className={'loop-dot tone-' + tone} aria-hidden="true" />
                  <span className="loop-iteration-n">{t('loop.ui.iterationNumber', { n: it.n })}</span>
                  <span className="loop-iteration-kind">{kindLabel(it.kind)}</span>
                  <span className={'loop-state-chip tone-' + tone}>{t(outcomeKeys[it.outcome] ?? 'loop.ui.outcome.stopped')}</span>
                  {dur && <span className="loop-iteration-meta">{dur}</span>}
                  <span className="loop-iteration-meta mono">{formatUsd(it.costUsd)}</span>
                  <span className="spacer" />
                  <button
                    type="button"
                    className="link-button"
                    data-testid="loop-iteration-reveal"
                    onClick={() => viewInPane(it.runId)}
                  >
                    {t('loop.ui.action.viewInPane')} →
                  </button>
                </div>
                {(it.changedFiles > 0 || it.added > 0 || it.removed > 0 || it.failed.length > 0 || (it.flaky?.length ?? 0) > 0) && (
                  <div className="loop-iteration-body">
                    {(it.changedFiles > 0 || it.added > 0 || it.removed > 0) && (
                      <>
                        <span>{t('loop.ui.iteration.changedFiles', { count: it.changedFiles })}</span>
                        <span className="loop-diff-add">+{it.added}</span>
                        <span className="loop-diff-del">−{it.removed}</span>
                      </>
                    )}
                    {(it.flaky?.length ?? 0) > 0 && (
                      <span className="loop-iteration-flaky" data-testid="loop-iteration-flaky" title={(it.flaky ?? []).map((id) => failedCriterionLabel(id, loop.criteria)).join('\n')}>
                        {t('loop.ui.iteration.flaky', { count: it.flaky?.length ?? 0 })}
                      </span>
                    )}
                    {it.failed.map((id) => (
                      <span key={id} className="loop-criterion-chip status-failed">
                        ✗ {failedCriterionLabel(id, loop.criteria)}
                      </span>
                    ))}
                  </div>
                )}
              </article>
            );
          })
        )}

        <div className="loop-timeline-start">
          <span>{t('loop.ui.timeline.started', { at: clockOf(loop.startedAt) || loop.startedAt })}</span>
          {loop.baseCommit && <span className="mono">{t('loop.ui.detail.baseCommit', { sha: loop.baseCommit.slice(0, 7) })}</span>}
        </div>
      </div>
    </section>
  );
}
