// MC-119: main-area loop detail view (mockup section A): header, stats, criteria chips (L1–L4), guard flags,
// and iteration timeline with 창에서 보기 revealing each iteration's runId in its pane.
import { useEffect, useMemo, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { SidebarToggle } from '../dashboard/Dashboard';
import { Icon } from '../icons/Icon';
import { clockOf } from '../shell/reportRules';
import { closeLoopDetail } from './events';
import { LoopProgressCard } from './LoopProgressCard';
import {
  criterionDetail, criterionTitle, drivenMinutes, formatDurationMs, formatMinutes, formatUsd, guardFlagWords, hasGuardFlags, improveEndWords, isFinished, iterationProgress, loopReview, meterFraction, offersDiscard, pauseReasonWords, phaseWords, ranLong, stateChip, stopReasonWords,
} from './model';
import { JudgementCard, LoopRoundCard, turnLabel } from './LoopRoundCard';
import { loopTurns, roundOf, whyTurn } from './rounds';
import type { CriterionStatus, LoopRecord } from './types';
import { useLoopRounds } from './useLoopRounds';
import './loops.css';

const criterionMark: Record<CriterionStatus, string> = {
  passed: '✓',
  failed: '✗',
  pending: '◌',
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

  // MC-153: merged with git rather than the app: the host sees it as it reads the worktree, and the loop then says so.
  const review = loopReview(loop, paneOpen);
  useEffect(() => {
    if (review === 'open') void bridge.call('paneWorktreeStatus', { id: loop.paneId }).catch(() => {});
  }, [bridge, loop.paneId, review]);

  const runAction = async (kind: 'pause' | 'resume' | 'stop' | 'forget', method: string) => {
    if (busy) return;
    setBusy(kind);
    setError(null);
    try {
      const answer = await bridge.call<{ forgotten?: boolean } | null>(method, { id: loop.id });
      // MC-190: the host asks first when the loop's own bot goes with it; kept, the loop stays open here.
      if (kind === 'forget' && answer?.forgotten !== false) closeLoopDetail();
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

  // MC-191: beside merging: the host says what would be lost and asks, then the loop, its bot and its pane go.
  const discards = offersDiscard(loop, paneOpen);
  const discardButton = (
    <button type="button" className="loop-btn danger" data-testid="loop-discard" disabled={busy !== null}
      title={t('loop.ui.action.discardHelp')} onClick={() => void runAction('forget', 'loopForget')}>
      {t('loop.ui.action.discard')}
    </button>
  );
  const chip = stateChip(loop, t);
  const { current, max } = iterationProgress(loop);
  const iterShare = meterFraction(current, max);
  const elapsed = drivenMinutes(loop, now);
  const long = ranLong(loop, now);
  const finished = isFinished(loop);
  const guardFlags = loop.guard?.flags ?? [];
  const touched = loop.guard?.touched ?? [];
  const showGuardCard = hasGuardFlags(loop) || touched.length > 0;
  const phaseLabel = loop.state === 'running' ? phaseWords(loop.phase, t) : '';
  // MC-132: a loop that paused itself says why, where a finished one says its stop reason.
  const stopLabel = pauseReasonWords(loop, t) || stopReasonWords(loop.stopReason, t);
  const checking = loop.state === 'running' && (loop.progress?.checks?.length ?? 0) > 0;
  const judgements = loop.judgements ?? [];
  const latestJudgeUnavailable = judgements.length > 0 && judgements[judgements.length - 1]?.verdict === 'unavailable'
    ? judgements[judgements.length - 1]
    : null;
  // MC-151: every turn in one line of time, the newest first.
  const { turns, loose } = useMemo(() => loopTurns(loop), [loop]);
  const newest = [...turns].reverse();
  const rounds = useLoopRounds(loop);
  const [openTurns, setOpenTurns] = useState<Record<string, boolean>>({});
  const jumpTo = (key: string) => {
    setOpenTurns((was) => ({ ...was, [key]: true }));
    document.getElementById('loop-turn-' + key)?.scrollIntoView({ block: 'start', behavior: 'smooth' });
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
            {discards && review !== 'open' && discardButton}
            {finished && (
              <button type="button" className="loop-btn" data-testid="loop-forget" disabled={busy !== null}
                title={loop.bot && paneOpen ? t('loop.ui.action.forgetHelp') : undefined} onClick={() => void runAction('forget', 'loopForget')}>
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
            {discards && review === 'open' && discardButton}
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

        {long && (
          <div className="loop-detail-long" role="status" data-testid="loop-detail-long">
            <span className="loop-dot tone-wait" aria-hidden="true" />
            <span>{t('loop.ui.long.banner', { time: formatMinutes(elapsed, t), set: formatMinutes(loop.limits.maxMinutes, t) })}</span>
          </div>
        )}
        {latestJudgeUnavailable?.reason && (
          <div className="loop-detail-long" role="status" data-testid="loop-judge-unavailable">
            <span className="loop-dot tone-wait" aria-hidden="true" />
            <span>{t('loop.ui.judge.title')} · {t('loop.ui.judge.unavailable')}: {latestJudgeUnavailable.reason}</span>
          </div>
        )}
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
              <span className={long ? 'tone-text-wait' : undefined} data-testid="loop-elapsed">{formatMinutes(elapsed, t)}</span>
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
              {(c.status === 'failed' || c.check.kind === 'checklist') && ev?.summary && (
                <span className="loop-criterion-evidence">· {ev.summary}</span>
              )}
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

        {newest.length > 1 && (
          <nav className="loop-strip" data-testid="loop-strip" aria-label={t('loop.ui.round.strip')}>
            {turns.map((turn) => {
              const label = turnLabel(turn, t);
              return (
                <button key={turn.key} type="button" className={'loop-strip-item' + (turn.running ? ' now' : '')} title={label.chip.label} onClick={() => jumpTo(turn.key)}>
                  <span className={'loop-dot tone-' + label.chip.tone} aria-hidden="true" />{label.name}
                </button>
              );
            })}
          </nav>
        )}
        {loop.judge && judgements.length === 0 && <p className="loop-after-empty">{t('loop.ui.judge.title')} · {t('loop.ui.judge.waiting')}</p>}
        {loop.improveEnd && (
          <p className="loop-after-empty" data-testid="loop-improve-end">{t('loop.ui.improve.title')} · {improveEndWords(loop.improveEnd, t)}</p>
        )}
        {loose.map((judgement, index) => <JudgementCard key={judgement.at + String(index)} judgement={judgement} />)}
        {newest.length === 0 && <div className="loop-timeline-empty">{t('loop.ui.timeline.empty')}</div>}
        {newest.map((turn) => (
          <LoopRoundCard
            key={turn.key}
            loop={loop}
            turn={turn}
            why={whyTurn(loop, turns, turns.indexOf(turn), t)}
            round={roundOf(rounds, turn)}
            open={openTurns[turn.key] ?? (turn.running || turn === newest[0])}
            now={now}
            onToggle={() => setOpenTurns((was) => ({ ...was, [turn.key]: !(was[turn.key] ?? (turn.running || turn === newest[0])) }))}
            onReveal={() => viewInPane(turn.runId)}
          />
        ))}

        <div className="loop-timeline-start">
          <span>{t('loop.ui.timeline.started', { at: clockOf(loop.startedAt) || loop.startedAt })}</span>
          {loop.baseCommit && <span className="mono">{t('loop.ui.detail.baseCommit', { sha: loop.baseCommit.slice(0, 7) })}</span>}
        </div>
      </div>
    </section>
  );
}
