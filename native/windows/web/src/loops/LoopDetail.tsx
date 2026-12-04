// MC-119 / MC-151: main-area loop result report: slim sticky bar, verdict hero, KPI scorecard,
// verification matrix, consolidated outcome summary, and interactive turn-by-turn journey.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import type { Bridge } from '../bridge/bridge';
import { SidebarToggle } from '../dashboard/Dashboard';
import { Icon } from '../icons/Icon';
import { clockOf } from '../shell/reportRules';
import { StatusGlyph } from '../shell/parts';
import { reducesMotion } from '../theme/tokens';
import { closeLoopDetail } from './events';
import { LoopFinishBar } from './LoopFinish';
import { LoopProgressCard } from './LoopProgressCard';
import { LoopCriteriaCard, LoopMetricCards, LoopOutcomeSummary, LoopReportHero } from './LoopReportSummary';
import {
  buildLoopFallbackOptions, drivenMinutes, formatMinutes, guardFlagWords, hasGuardFlags, isFinished, loopContinues, loopFallbackAgents, loopMergeAction,
  loopOffersResolve, offersDiscard, noJudgement, pauseReasonWords, phaseWords, ranLong, stateChip, stopReasonWords, supportsLoopUsageLimitFallback,
} from './model';
import type { WizardModel } from '../shell/botWizardRules';
import { JudgementCard, LoopRoundCard, turnLabel } from './LoopRoundCard';
import {
  buildLoopReport, filterTurns, formatLoopReportMarkdown,
  type TurnFilter,
} from './report';
import { roundOf, whyTurn, type LoopRoundsAnswer, type LoopTurn } from './rounds';
import type { WorktreeStatus } from '../pane/worktree';
import type { LoopRecord } from './types';
import { useLoopRounds } from './useLoopRounds';
import './loops.css';

/**
 * Copies the loop report Markdown through the host's `auditCopy` RPC so secrets, credentials,
 * emails, and local user paths are redacted before reaching the system clipboard.
 * Fails closed (never falls back to unredacted browser clipboard APIs) if the host call fails.
 */
export async function copyLoopReport(
  bridge: Pick<Bridge, 'call'>,
  markdown: string,
): Promise<{ copied: boolean; redacted: number; error?: string }> {
  if (!markdown) return { copied: false, redacted: 0 };
  try {
    const answer = await bridge.call<{ copied?: boolean; redacted?: number } | null>('auditCopy', { text: markdown });
    if (answer?.copied) {
      return { copied: true, redacted: typeof answer.redacted === 'number' ? answer.redacted : 0 };
    }
    return { copied: false, redacted: 0 };
  } catch (failure) {
    return { copied: false, redacted: 0, error: failure instanceof Error ? failure.message : String(failure) };
  }
}

export function LoopDetail({ loop, initialRounds = null }: { loop: LoopRecord; initialRounds?: LoopRoundsAnswer | null }) {
  const { t, bridge, store } = useServices();
  const [busy, setBusy] = useState<'pause' | 'resume' | 'stop' | 'forget' | 'merge' | 'resolve' | 'fallback' | null>(null);
  const [wizardAgents, setWizardAgents] = useState<WizardModel['agents'] | null>(null);
  // MC-206: what the last merge said when it did not merge, and whether the bot was asked to resolve a conflict.
  const [mergeSaid, setMergeSaid] = useState<string | null>(null);
  const [resolveSent, setResolveSent] = useState(false);
  const [worktreeStatus, setWorktreeStatus] = useState<WorktreeStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const [copying, setCopying] = useState(false);
  const [copied, setCopied] = useState(false);
  const [filter, setFilter] = useState<TurnFilter>('all');
  const [openTurns, setOpenTurns] = useState<Record<string, boolean>>({});
  const copiedTimer = useRef<number | null>(null);
  const mounted = useRef(true);
  const activeLoopId = useRef(loop.id);
  const copySeq = useRef(0);

  const paneOpen = useStoreSelector((state) => state.snapshot?.sessions.some((s) => s.id === loop.paneId) ?? false);
  const paneTitle = useStoreSelector((state) => state.snapshot?.sessions.find((s) => s.id === loop.paneId)?.title);
  const paneProvider = useStoreSelector((state) => state.snapshot?.sessions.find((s) => s.id === loop.paneId)?.provider ?? '');
  const labsHandoff = useStoreSelector((state) => state.snapshot?.usageLimitHandoff === true);
  const loopWorkspace = useStoreSelector((state) => state.snapshot?.workspaces.find((w) => w.id === loop.workspaceId));
  // MC-135: the loop's own bot works on a branch of its own worktree.
  const branch = useStoreSelector((state) => state.snapshot?.sessions.find((s) => s.id === loop.paneId)?.paneWorktree?.branch);
  const baseBranch = useStoreSelector((state) => state.snapshot?.sessions.find((s) => s.id === loop.paneId)?.paneWorktree?.baseBranch);
  const botWorking = useStoreSelector((state) => state.snapshot?.sessions.find((s) => s.id === loop.paneId)?.status === 'running');

  // Refresh elapsed time while the loop is running.
  useEffect(() => {
    if (loop.state !== 'running') return;
    const timer = window.setInterval(() => setNow(Date.now()), 15_000);
    return () => window.clearInterval(timer);
  }, [loop.state]);

  // Reset per-loop local UI state and cancel any pending copy feedback when switching loops.
  useEffect(() => {
    activeLoopId.current = loop.id;
    copySeq.current += 1;
    if (copiedTimer.current !== null) {
      window.clearTimeout(copiedTimer.current);
      copiedTimer.current = null;
    }
    setError(null);
    setCopying(false);
    setCopied(false);
    setFilter('all');
    setOpenTurns({});
  }, [loop.id]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current);
    };
  }, []);

  const loadedRounds = useLoopRounds(loop);
  const rounds = loadedRounds ?? initialRounds;

  const report = useMemo(() => buildLoopReport(loop, rounds, paneOpen), [loop, rounds, paneOpen]);

  // MC-153: merged with git rather than the app: the host sees it as it reads the worktree, and the loop then says so.
  // MC-203: the same status tells the report which merge the bot pane would offer.
  const refreshWorktree = useCallback(() => {
    void bridge.call<WorktreeStatus | null>('paneWorktreeStatus', { id: loop.paneId })
      .then((value) => { if (mounted.current) setWorktreeStatus(value ?? null); }, () => {});
  }, [bridge, loop.paneId]);
  useEffect(() => {
    if (report.review === 'open') refreshWorktree();
    else setWorktreeStatus(null);
  }, [refreshWorktree, report.review, botWorking]);
  useEffect(() => { setMergeSaid(null); setResolveSent(false); }, [loop.id]);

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

  const runActionRef = useRef(runAction);
  runActionRef.current = runAction;

  // MC-203: the bot pane's own merge, from here: the host checks and asks first, records the merge on the loop and tidies the pane.
  const mergeAction = report.review === 'open' ? loopMergeAction(worktreeStatus) : null;
  // MC-206: after a conflict the bot can be asked to bring the base in and resolve it; merged again once it is done.
  const offersResolve = report.review === 'open' && loopOffersResolve(worktreeStatus);
  const runPaneAction = async (kind: 'merge' | 'resolve', action: string) => {
    if (busy) return;
    setBusy(kind);
    setError(null);
    setMergeSaid(null);
    try {
      const answer = await bridge.call<{ said?: string } | null>('paneWorktreeAction', { id: loop.paneId, action });
      if (!mounted.current) return;
      if (answer?.said) setMergeSaid(answer.said);
      setResolveSent(kind === 'resolve' && !answer?.said);
    } catch (failure) {
      if (mounted.current) setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      if (mounted.current) setBusy(null);
      refreshWorktree();
    }
  };
  const runPaneActionRef = useRef(runPaneAction);
  runPaneActionRef.current = runPaneAction;
  const onMerge = useCallback(() => { if (mergeAction) void runPaneActionRef.current('merge', mergeAction); }, [mergeAction]);
  const onResolve = useCallback(() => { void runPaneActionRef.current('resolve', 'resolve'); }, []);
  const base = baseBranch || 'main';
  const mergeNote = report.review !== 'open' ? null
    : botWorking && resolveSent ? t('loop.ui.detail.resolving')
      : offersResolve ? t('loop.ui.detail.conflict', { base })
        : mergeSaid ? t('loop.ui.detail.mergeRefused', { reason: mergeSaid }) : null;
  // 폐기 and 루프 완료 are one call: the host says what would be lost, if anything, and asks.
  const onForget = useCallback(() => { void runActionRef.current('forget', 'loopForget'); }, []);

  // Reveals `runId` in its pane the exact way the notices box (ReportBox.tsx) does.
  const viewInPane = useCallback((runId?: string | null) => {
    if (!store.getState().snapshot?.sessions.some((s) => s.id === loop.paneId)) {
      setError(t('loop.ui.paneGone'));
      return;
    }
    closeLoopDetail();
    store.dispatch({ kind: 'choose', paneId: loop.paneId });
    void bridge.call('selectSession', { id: loop.paneId }).catch(() => {});
    store.dispatch({ kind: 'aim', paneId: loop.paneId, ...(runId ? { runId } : {}) });
  }, [bridge, loop.paneId, store, t]);

  const handleViewPane = useCallback(() => viewInPane(null), [viewInPane]);

  const handleCopyReport = async () => {
    if (copying) return;
    const seq = ++copySeq.current;
    const loopId = loop.id;
    setCopying(true);
    const md = formatLoopReportMarkdown(loop, rounds, t, { now, paneOpen, branch });
    const result = await copyLoopReport(bridge, md);
    if (!mounted.current || activeLoopId.current !== loopId || copySeq.current !== seq) return;
    setCopying(false);
    if (!result.copied) {
      if (result.error) setError(t('turnAudit.copyFailed', { reason: result.error }));
      return;
    }
    setError(null);
    setCopied(true);
    if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current);
    copiedTimer.current = window.setTimeout(() => {
      copiedTimer.current = null;
      if (mounted.current && activeLoopId.current === loopId) setCopied(false);
    }, 2000);
  };

  // MC-191: beside merging: the host says what would be lost and asks, then the loop, its bot and its pane go.
  const discards = offersDiscard(loop, paneOpen);
  const discardButton = (
    <button type="button" className="loop-btn danger" data-testid="loop-discard" disabled={busy !== null}
      title={t('loop.ui.action.discardHelp')} onClick={onForget}>
      {t('loop.ui.action.discard')}
    </button>
  );
  const chip = stateChip(loop, t);
  const elapsed = drivenMinutes(loop, now);
  const long = ranLong(loop, now);
  const finished = isFinished(loop);
  const showFallbackControl =
    labsHandoff
    && !finished
    && supportsLoopUsageLimitFallback(paneProvider)
    && Boolean(loopWorkspace && !loopWorkspace.ssh && !loopWorkspace.remote);

  useEffect(() => {
    if (!showFallbackControl) return;
    let active = true;
    void bridge.call<WizardModel>('botWizard').then(
      (model) => { if (active && Array.isArray(model?.agents)) setWizardAgents(model.agents); },
      () => {},
    );
    return () => { active = false; };
  }, [bridge, showFallbackControl]);

  const { options: fallbackOptions, noneReady: fallbackNoneReady } = useMemo(
    () => buildLoopFallbackOptions(wizardAgents, paneProvider, loop.usageLimitFallback),
    [wizardAgents, paneProvider, loop.usageLimitFallback],
  );

  const updateFallback = useCallback(async (next: string | null) => {
    setBusy('fallback');
    setError(null);
    try {
      await bridge.call('loopSetUsageLimitFallback', { id: loop.id, fallback: next ?? 'off' });
    } catch (failure) {
      if (mounted.current) setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      if (mounted.current) setBusy(null);
    }
  }, [bridge, loop.id]);

  const switchedFromLabel = loop.switchedFromProvider
    ? (loopFallbackAgents.find((a) => a.id === loop.switchedFromProvider)?.label ?? loop.switchedFromProvider)
    : null;
  const activeAgentLabel = paneProvider
    ? (loopFallbackAgents.find((a) => a.id === paneProvider)?.label ?? paneProvider)
    : null;
  const guardFlags = loop.guard?.flags ?? [];
  const touched = loop.guard?.touched ?? [];
  const showGuardCard = hasGuardFlags(loop) || touched.length > 0;
  const phaseLabel = loop.state === 'running' ? phaseWords(loop.phase, t) : '';
  // MC-132: a loop that paused itself says why, where a finished one says its stop reason.
  const stopLabel = pauseReasonWords(loop, t) || stopReasonWords(loop.stopReason, t);
  const checking = loop.state === 'running' && (loop.progress?.checks?.length ?? 0) > 0;
  const judgements = loop.judgements ?? [];
  const latestJudgeUnavailable = judgements.length > 0 && noJudgement(judgements[judgements.length - 1]?.verdict)
    ? judgements[judgements.length - 1]
    : null;
  // MC-151: every turn in one line of time, the newest first.
  const { turns, looseJudgements } = report;
  const turnIndexByKey = useMemo(() => new Map(turns.map((turn, idx) => [turn.key, idx])), [turns]);
  const newest = useMemo(() => [...turns].reverse(), [turns]);
  const showFilters = turns.length > 1 && (report.issueTurnCount > 0 || report.improvementTurnCount > 0);
  const activeFilter: TurnFilter =
    !showFilters ||
    (filter === 'issues' && report.issueTurnCount === 0) ||
    (filter === 'improvements' && report.improvementTurnCount === 0)
      ? 'all'
      : filter;
  const filteredNewest = useMemo(() => filterTurns(newest, activeFilter), [newest, activeFilter]);

  const filterStateRef = useRef({ activeFilter, filteredNewest });
  filterStateRef.current = { activeFilter, filteredNewest };

  const isTurnOpen = (turn: LoopTurn) => openTurns[turn.key] ?? (turn.running || turn === newest[0]);
  const allShownOpen = filteredNewest.length > 0 && filteredNewest.every(isTurnOpen);

  const toggleAllTurns = () => {
    const nextOpen = !allShownOpen;
    setOpenTurns((was) => {
      const updated = { ...was };
      for (const turn of filteredNewest) updated[turn.key] = nextOpen;
      return updated;
    });
  };

  const jumpTo = useCallback((key: string) => {
    const { activeFilter: curFilter, filteredNewest: curShown } = filterStateRef.current;
    const needsReset = curFilter !== 'all' && !curShown.some((turn) => turn.key === key);
    if (needsReset) setFilter('all');
    setOpenTurns((was) => (was[key] === true ? was : { ...was, [key]: true }));
    const scroll = () =>
      document.getElementById('loop-turn-' + key)?.scrollIntoView({
        block: 'start',
        behavior: reducesMotion() ? 'auto' : 'smooth',
      });
    if (needsReset && typeof requestAnimationFrame === 'function') requestAnimationFrame(scroll);
    else scroll();
  }, []);

  return (
    <section className="loop-detail" data-testid="loop-detail" data-loop-id={loop.id}>
      <header className="loop-detail-header">
        <div className="loop-detail-title-row">
          <SidebarToggle />
          {loop.state === 'running'
            ? <StatusGlyph tone="run" size={14} />
            : <span className={'loop-dot tone-' + chip.tone} aria-hidden="true" />}
          <h2 className="loop-detail-title" title={loop.title}>{loop.title}</h2>
          <span className={'loop-state-chip tone-' + chip.tone} data-testid="loop-detail-state">
            {phaseLabel ? `${chip.label} · ${phaseLabel}` : chip.label}
          </span>
          <span className="spacer" />
          <div className="loop-detail-actions">
            <button
              type="button"
              className={'loop-btn' + (copied ? ' copied' : '')}
              data-testid="loop-copy-report"
              disabled={copying}
              title={t('loop.ui.report.copyHelp')}
              onClick={() => void handleCopyReport()}
            >
              <Icon name={copied ? 'check' : 'copy'} size={12} weight={2} />
              <span aria-live="polite">{t(copied ? 'loop.ui.report.copied' : 'loop.ui.report.copy')}</span>
            </button>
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
            {discards && loop.state !== 'passed' && discardButton}
            {/* MC-208: stopped by the person (or a turn that ended badly), fixed in the bot's pane: the loop goes on from here. */}
            {loopContinues(loop, paneOpen) && (
              <button type="button" className="loop-btn primary" data-testid="loop-continue" disabled={busy !== null || botWorking}
                title={t(botWorking ? 'loop.ui.action.continueBusy' : 'loop.ui.action.continueHelp')} onClick={() => void runAction('resume', 'loopResume')}>
                <Icon name="play" size={12} weight={2.2} />
                <span>{t('loop.ui.action.continue')}</span>
              </button>
            )}
            {/* MC-231: a loop that passed is finished from the bar under its report. */}
            {finished && loop.state !== 'passed' && (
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
      </header>

      <div className="loop-detail-body">
        <div className="loop-detail-container">
          <LoopReportHero
            loop={loop}
            report={report}
            stopLabel={stopLabel}
            paneTitle={paneTitle}
            branch={branch}
            rounds={rounds}
            onViewPane={handleViewPane}
            onJumpToTurn={jumpTo}
          />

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
          {switchedFromLabel && activeAgentLabel && switchedFromLabel !== activeAgentLabel && (
            <div className="loop-detail-long" role="status" data-testid="loop-detail-switched">
              <Icon name="refresh-cw" size={12} weight={2} />
              <span>{t('loop.ui.fallback.switchedNote', { from: switchedFromLabel, to: activeAgentLabel })}</span>
            </div>
          )}
          {showFallbackControl && (
            <div className="loop-detail-fallback" data-testid="loop-detail-fallback">
              <label className="loop-detail-fallback-toggle">
                <input
                  type="checkbox"
                  data-testid="loop-detail-fallback-toggle"
                  checked={Boolean(loop.usageLimitFallback)}
                  disabled={busy !== null}
                  onChange={(event) => void updateFallback(event.target.checked ? 'auto' : null)}
                />
                <span>{t('loop.ui.fallback.toggle')}</span>
              </label>
              {Boolean(loop.usageLimitFallback) && (
                <select
                  className="dialog-field loop-detail-fallback-select"
                  data-testid="loop-detail-fallback-agent"
                  aria-label={t('loop.ui.fallback.agent')}
                  value={loop.usageLimitFallback ?? 'auto'}
                  disabled={busy !== null}
                  onChange={(event) => void updateFallback(event.target.value)}
                >
                  <option value="auto">{t('loop.ui.fallback.auto')}</option>
                  {fallbackOptions.map((a) => (
                    <option key={a.id} value={a.id}>{a.label}</option>
                  ))}
                </select>
              )}
              {Boolean(loop.usageLimitFallback) && fallbackNoneReady && (
                <p className="loop-detail-fallback-hint" data-testid="loop-detail-fallback-none-ready">
                  {t('loop.ui.fallback.noneReady')}
                </p>
              )}
            </div>
          )}
          {error && <div className="loop-detail-error" role="alert" data-testid="loop-detail-error">{error}</div>}

          <LoopProgressCard loop={loop} onOpenBot={handleViewPane} />

          <LoopMetricCards loop={loop} report={report} elapsed={elapsed} long={long} />

          <LoopCriteriaCard loop={loop} report={report} checking={checking} />

          {showGuardCard && (
            <article className="loop-guard-card" data-testid="loop-guard-card">
              <div className="loop-guard-head">
                <Icon name="shield" size={14} weight={2} className="tone-text-wait" />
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

          <LoopOutcomeSummary loop={loop} report={report} onJumpToTurn={jumpTo} />

          <section className="loop-timeline-section" aria-label={t('loop.ui.report.timelineTitle')}>
            <div className="loop-timeline-header">
              <Icon name="list-checks" size={14} weight={1.9} className="loop-report-card-icon" />
              <h3 className="loop-report-card-title">{t('loop.ui.report.timelineTitle')}</h3>
              {turns.length > 0 && (
                <span className="loop-iteration-kind mono">{t('loop.ui.report.turnsCount', { count: turns.length })}</span>
              )}
              <span className="spacer" />
              {showFilters && (
                <div className="loop-filter-segmented" role="group" aria-label={t('loop.ui.report.timelineTitle')}>
                  <button
                    type="button"
                    className={'loop-filter-btn' + (activeFilter === 'all' ? ' active' : '')}
                    data-testid="loop-filter-all"
                    aria-pressed={activeFilter === 'all'}
                    onClick={() => setFilter('all')}
                  >
                    {t('loop.ui.report.filter.all')}
                  </button>
                  {report.issueTurnCount > 0 && (
                    <button
                      type="button"
                      className={'loop-filter-btn' + (activeFilter === 'issues' ? ' active' : '')}
                      data-testid="loop-filter-issues"
                      aria-pressed={activeFilter === 'issues'}
                      onClick={() => setFilter('issues')}
                    >
                      {t('loop.ui.report.filter.issues')} ({report.issueTurnCount})
                    </button>
                  )}
                  {report.improvementTurnCount > 0 && (
                    <button
                      type="button"
                      className={'loop-filter-btn' + (activeFilter === 'improvements' ? ' active' : '')}
                      data-testid="loop-filter-improvements"
                      aria-pressed={activeFilter === 'improvements'}
                      onClick={() => setFilter('improvements')}
                    >
                      {t('loop.ui.report.filter.improvements')} ({report.improvementTurnCount})
                    </button>
                  )}
                </div>
              )}
              {filteredNewest.length > 1 && (
                <button
                  type="button"
                  className="loop-btn ghost loop-toggle-all"
                  data-testid="loop-toggle-all"
                  onClick={toggleAllTurns}
                >
                  <Icon name={allShownOpen ? 'fold-vertical' : 'unfold-vertical'} size={12} weight={2} />
                  <span>{t(allShownOpen ? 'loop.ui.report.collapseAll' : 'loop.ui.report.expandAll')}</span>
                </button>
              )}
            </div>

            {newest.length > 1 && (
              <nav className="loop-strip" data-testid="loop-strip" aria-label={t('loop.ui.round.strip')}>
                {turns.map((turn, idx) => {
                  const label = turnLabel(turn, t);
                  const open = isTurnOpen(turn);
                  return (
                    <span key={turn.key} className="loop-strip-node">
                      {idx > 0 && <span className="loop-strip-connector" aria-hidden="true" />}
                      <button
                        type="button"
                        className={'loop-strip-item tone-' + label.chip.tone + (turn.running ? ' now' : '') + (open ? ' open' : '')}
                        title={`${label.name} · ${label.kind} · ${label.chip.label}`}
                        onClick={() => jumpTo(turn.key)}
                      >
                        <span className={'loop-dot tone-' + label.chip.tone} aria-hidden="true" />
                        <span className="loop-strip-name">{label.name}</span>
                        <span className="loop-strip-sub">{label.chip.label}</span>
                      </button>
                    </span>
                  );
                })}
              </nav>
            )}

            {looseJudgements.map((judgement, index) => (
              <div key={judgement.at + String(index)} className="loop-report-card">
                <JudgementCard judgement={judgement} />
              </div>
            ))}

            {newest.length === 0 ? (
              <div className="loop-timeline-empty">{t('loop.ui.timeline.empty')}</div>
            ) : filteredNewest.length === 0 ? (
              <div className="loop-timeline-empty">{t('loop.ui.report.filterEmpty')}</div>
            ) : (
              filteredNewest.map((turn) => {
                const open = isTurnOpen(turn);
                return (
                  <LoopRoundCard
                    key={turn.key}
                    loop={loop}
                    turn={turn}
                    why={open ? whyTurn(loop, turns, turnIndexByKey.get(turn.key) ?? -1, t) : ''}
                    round={roundOf(rounds, turn)}
                    open={open}
                    now={now}
                    onToggle={() => setOpenTurns((was) => ({ ...was, [turn.key]: !(was[turn.key] ?? (turn.running || turn === newest[0])) }))}
                    onReveal={() => viewInPane(turn.runId)}
                  />
                );
              })
            )}

            <div className="loop-timeline-start">
              <Icon name="clock" size={12} weight={1.9} />
              <span>{t('loop.ui.timeline.started', { at: clockOf(loop.startedAt) || loop.startedAt })}</span>
              {loop.baseCommit && <span className="mono">{t('loop.ui.detail.baseCommit', { sha: loop.baseCommit.slice(0, 7) })}</span>}
            </div>
          </section>
        </div>
      </div>
      {loop.state === 'passed' && (
        <LoopFinishBar
          loop={loop}
          report={report}
          onViewPane={handleViewPane}
          onDiscard={discards ? onForget : undefined}
          busy={busy !== null}
          mergeAction={mergeAction}
          baseBranch={baseBranch}
          onMerge={onMerge}
          onResolve={offersResolve && !botWorking ? onResolve : undefined}
          mergeBlocked={botWorking}
          mergeNote={mergeNote}
          onCloseLoop={onForget}
        />
      )}
    </section>
  );
}
