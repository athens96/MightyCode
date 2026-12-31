// MC-119 / MC-151: main-area loop result report: slim sticky bar, verdict hero, KPI scorecard,
// verification matrix, consolidated outcome summary, and interactive turn-by-turn journey.
import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { useOffers } from '../app/offers';
import type { Bridge } from '../bridge/bridge';
import { ReferenceContext } from '../conversation/referenceClick';
import type { ReferenceTarget } from '../conversation/references';
import { useVirtualList } from '../conversation/virtualList';
import { startVisibleInterval } from '../app/visibility';
import { Icon } from '../icons/Icon';
import { clockOf } from '../shell/reportRules';
import { SidebarToggle, StatusGlyph } from '../shell/parts';
import { reducesMotion } from '../theme/tokens';
import { closeLoopDetail } from './events';
import { LoopFinishBar } from './LoopFinish';
import { LoopPointsCard } from './LoopPoints';
import { LoopProposalsCard } from './LoopProposals';
import { LoopProgressCard } from './LoopProgressCard';
import { LoopCriteriaCard, LoopMetricCards, LoopOutcomeSummary, LoopReportHero } from './LoopReportSummary';
import {
  buildLoopFallbackOptions, drivenMinutes, formatMinutes, guardFlagWords, hasGuardFlags, isFinished, loopContinues, loopRunsAgain, roundsPerRun, loopFallbackAgents, loopMergeAction,
  loopOffersResolve, MAXIMUM_AGENT_NOTE_CHARS, mergeStepActive, mergeStepLine, offersDiscard, noJudgement, pauseGuideKey, pauseReasonWords, phaseWords, progressShown, ranLong, sanitizeDisplayText, stateChip, stopReasonWords, waitingProposals,
  supportsLoopUsageLimitFallback, whyProgressNow, hasReleaseTask,
} from './model';
import type { WizardModel } from '../shell/botWizardRules';
import { JudgementCard, LoopRoundCard, turnLabel } from './LoopRoundCard';
import {
  buildLoopReport, filterTurns, formatLoopReportMarkdown,
  type TurnFilter,
} from './report';
import { roundOf, whyTurn, type LoopRoundsAnswer, type LoopTurn } from './rounds';
import type { WorktreeStatus } from '../pane/worktree';
import type { RepoTasksListResponse } from '../tasks/taskRunnerModel';
import type { LoopAgentNote, LoopRecord } from './types';
import { useLoopRounds } from './useLoopRounds';
import { LoopWhyStopped } from './LoopWhyStopped';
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

/** Opens Project Tasks pinned to the main workspace folder (`paneId: null`), never the loop bot's worktree. */
export function openMainProjectTasks(workspaceId: string) {
  window.dispatchEvent(new CustomEvent('mighty:open-tasks', {
    detail: { workspaceId, paneId: null },
  }));
}

/** Closes Loop Detail so Shell reveals `<Layout>`, selects the main workspace, and opens its Work Map pane. */
export function openMainProjectWorkMap(
  workspaceId: string,
  bridge: Pick<Bridge, 'call'>,
) {
  if (!workspaceId) return;
  closeLoopDetail();
  void bridge.call('selectWorkspace', { id: workspaceId }).catch(() => {});
  void bridge.call('openWorkMap', { workspaceId }).catch(() => {});
}

/**
 * Opens a clickable file reference from a loop report in the local editor.
 * Includes `workspaceId` so the host falls back to the main project folder once the bot pane/worktree is cleaned up after merge.
 */
export function openLoopReference(
  loop: Pick<LoopRecord, 'paneId' | 'workspaceId'>,
  target: ReferenceTarget,
  bridge: Pick<Bridge, 'call'>,
  remote = false,
) {
  if (remote) return;
  void bridge.call('openInEditor', {
    source: 'reference',
    paneId: loop.paneId,
    ...(loop.workspaceId ? { workspaceId: loop.workspaceId } : {}),
    path: target.path,
    ...(target.line ? { line: target.line } : {}),
  }).catch(() => {});
}

const EMPTY_AGENT_NOTES: readonly LoopAgentNote[] = [];

/**
 * Isolated memoized card for peer agent status messages so typing into the non-interrupting note input
 * never re-renders `LoopDetail`, its report cards, or its turn timeline on every keystroke.
 */
export const LoopAgentNotesCard = memo(function LoopAgentNotesCard({
  loopId,
  notes,
  finished,
  disabled,
  onError,
}: {
  loopId: string;
  notes: readonly LoopAgentNote[];
  finished: boolean;
  disabled: boolean;
  onError: (message: string | null) => void;
}) {
  const { t, bridge } = useServices();
  const [noteText, setNoteText] = useState('');
  const [sending, setSending] = useState(false);
  const mounted = useRef(true);
  const activeLoopId = useRef(loopId);

  useEffect(() => {
    activeLoopId.current = loopId;
    setNoteText('');
    setSending(false);
  }, [loopId]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  if (finished && notes.length === 0) return null;

  const send = async () => {
    const trimmed = noteText.trim();
    if (!trimmed || sending || disabled) return;
    const targetLoopId = loopId;
    setSending(true);
    onError(null);
    try {
      await bridge.call('loopAddNote', { id: targetLoopId, text: trimmed, from: 'user' });
      if (mounted.current && activeLoopId.current === targetLoopId) setNoteText('');
    } catch (failure) {
      if (mounted.current && activeLoopId.current === targetLoopId) {
        onError(failure instanceof Error ? failure.message : String(failure));
      }
    } finally {
      if (mounted.current && activeLoopId.current === targetLoopId) setSending(false);
    }
  };

  return (
    <section className="loop-report-card loop-notes-card" data-testid="loop-agent-notes">
      <div className="loop-report-card-head">
        <Icon name="message-square-text" size={14} weight={1.9} className="loop-report-card-icon" />
        <h3 className="loop-report-card-title">{t('loop.ui.notes.title')}</h3>
        {notes.length > 0 && <span className="loop-iteration-kind mono">{notes.length}</span>}
        <span className="spacer" />
        {!finished && <span className="loop-iteration-meta">{t('loop.ui.notes.hint')}</span>}
      </div>
      {notes.length > 0 && (
        <ul className="loop-notes-list">
          {notes.map((note) => (
            <li key={note.id} className="loop-note-row" data-testid="loop-agent-note">
              <div className="loop-note-head">
                <span className="loop-note-from">{sanitizeDisplayText(note.from)}</span>
                <span className={'loop-state-chip ' + (note.delivered ? 'tone-done' : 'tone-run')}>
                  {t(note.delivered ? 'loop.ui.notes.delivered' : 'loop.ui.notes.pending')}
                </span>
                <span className="spacer" />
                <span className="loop-iteration-meta">{clockOf(note.at) || note.at}</span>
              </div>
              <p className="loop-note-text">{sanitizeDisplayText(note.text)}</p>
            </li>
          ))}
        </ul>
      )}
      {!finished && (
        <form
          className="loop-note-form"
          onSubmit={(event) => {
            event.preventDefault();
            void send();
          }}
        >
          <input
            type="text"
            className="dialog-field loop-note-input"
            data-testid="loop-note-input"
            value={noteText}
            maxLength={MAXIMUM_AGENT_NOTE_CHARS}
            disabled={sending || disabled}
            placeholder={t('loop.ui.notes.placeholder')}
            aria-label={t('loop.ui.notes.placeholder')}
            onChange={(event) => {
              onError(null);
              setNoteText(event.target.value);
            }}
          />
          <button
            type="submit"
            className="loop-btn"
            data-testid="loop-note-send"
            disabled={sending || disabled || noteText.trim().length === 0}
          >
            {t('loop.ui.notes.send')}
          </button>
        </form>
      )}
    </section>
  );
});

export function LoopDetail({ loop, initialRounds = null }: { loop: LoopRecord; initialRounds?: LoopRoundsAnswer | null }) {
  const { t, bridge, store } = useServices();
  const offers = useOffers();
  const [busy, setBusy] = useState<'pause' | 'resume' | 'stop' | 'forget' | 'delete' | 'merge' | 'resolve' | 'pr' | 'fallback' | 'release' | null>(null);
  // MC-467: whether the main project has a release task to run after the merge (null: not known yet), and what the release handoff said.
  const [releaseTask, setReleaseTask] = useState<boolean | null>(null);
  const [releaseSaid, setReleaseSaid] = useState<string | null>(null);
  const [wizardAgents, setWizardAgents] = useState<WizardModel['agents'] | null>(null);
  // MC-206: what the last merge said when it did not merge, and whether the bot was asked to resolve a conflict.
  const [mergeSaid, setMergeSaid] = useState<string | null>(null);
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

  const {
    paneOpen, paneTitle, paneProvider, labsHandoff, loopWorkspaceRemote, hasWorkspace, branch, baseBranch, botWorking,
  } = useStoreSelector(
    (state) => {
      const snap = state.snapshot;
      const session = snap?.sessions.find((s) => s.id === loop.paneId);
      const ws = snap?.workspaces.find((w) => w.id === loop.workspaceId);
      const kept = ws?.keptPaneWorktrees?.find((k) => k.sessionId === loop.paneId)?.worktree;
      return {
        paneOpen: Boolean(session),
        paneTitle: session?.title,
        paneProvider: session?.provider ?? '',
        labsHandoff: snap?.usageLimitHandoff === true,
        loopWorkspaceRemote: Boolean(ws?.ssh || ws?.remote),
        hasWorkspace: Boolean(ws),
        // MC-135: the loop's own bot works on a branch of its own worktree; after merge cleanup, keep the recorded target branch.
        branch: session?.paneWorktree?.branch || kept?.branch,
        baseBranch: loop.mergedBaseBranch || session?.paneWorktree?.baseBranch || kept?.baseBranch || undefined,
        botWorking: session?.status === 'running',
      };
    },
    shallowEqual,
  );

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
    setMergeSaid(null);
    setReleaseSaid(null);
    setReleaseTask(null);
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
    const loopId = loop.id;
    void bridge.call<WorktreeStatus | null>('paneWorktreeStatus', { id: loop.paneId })
      .then((value) => { if (mounted.current && activeLoopId.current === loopId) setWorktreeStatus(value ?? null); }, () => {});
  }, [bridge, loop.id, loop.paneId]);
  // MC-352: read again as the merge step moves on (the bot resolved the conflict, the criteria were checked, it merged), and every 20 s
  // while the report waits for a merge, as the pane's bar does: a status read before the step ended no longer holds the merge back.
  const merges = offers.has('loopMerge');
  const stepKey = `${loop.mergeStep?.stage ?? ''}:${loop.mergeStep?.attempt ?? ''}:${loop.mergeStep?.note ?? ''}:${loop.mergedCommit ?? ''}`;
  useEffect(() => {
    if (report.review !== 'open' || !merges) {
      setWorktreeStatus(null);
      return undefined;
    }
    return startVisibleInterval(20_000, refreshWorktree, { immediate: true, runOnResume: true });
  }, [refreshWorktree, report.review, merges, botWorking, stepKey]);

  const runAction = async (kind: 'pause' | 'resume' | 'stop' | 'forget' | 'delete', method: string) => {
    if (busy) return;
    const loopId = loop.id;
    setBusy(kind);
    setError(null);
    try {
      // MC-249: 루프 완료 (`forget`) keeps the loop and this report (it moves to 완료); 지우기 (`delete`) takes a completed one away.
      const answer = await bridge.call<{ completed?: boolean; deleted?: number } | null>(method, kind === 'delete' ? { ids: [loopId] } : { id: loopId });
      if (!mounted.current || activeLoopId.current !== loopId) return;
      // MC-190: the host asks first when the loop's own bot goes with it; kept, nothing changes here.
      if (kind === 'forget' && answer?.completed !== false && loop.workspaceId) {
        void bridge.call('selectWorkspace', { id: loop.workspaceId }).catch(() => {});
      }
      if (kind === 'delete' && (answer?.deleted ?? 0) > 0) closeLoopDetail();
    } catch (failure) {
      if (mounted.current && activeLoopId.current === loopId) {
        setError(failure instanceof Error ? failure.message : String(failure));
      }
    } finally {
      if (mounted.current && activeLoopId.current === loopId) setBusy(null);
    }
  };

  const runActionRef = useRef(runAction);
  runActionRef.current = runAction;

  // MC-203: the bot pane's own merge, from here: the host checks and asks first, records the merge on the loop and tidies the pane.
  const mergeAction = report.review === 'open' ? loopMergeAction(worktreeStatus) : null;
  // MC-206: after a conflict the bot can be asked to bring the base in and resolve it; merged again once it is done.
  const offersResolve = report.review === 'open' && loopOffersResolve(worktreeStatus);
  const runPaneAction = async (kind: 'merge' | 'resolve' | 'pr', action: string) => {
    if (busy) return;
    const loopId = loop.id;
    setBusy(kind);
    setError(null);
    setMergeSaid(null);
    try {
      // MC-248: merging (and resolving) is a step of the loop: on a conflict the host asks the bot, checks the criteria again and merges.
      const answer = kind === 'pr'
        ? await bridge.call<{ said?: string } | null>('paneWorktreeAction', { id: loop.paneId, action })
        : await bridge.call<{ said?: string } | null>('loopMerge', { id: loopId });
      if (!mounted.current || activeLoopId.current !== loopId) return;
      if (answer?.said) setMergeSaid(answer.said);
    } catch (failure) {
      if (mounted.current && activeLoopId.current === loopId) {
        setError(failure instanceof Error ? failure.message : String(failure));
      }
    } finally {
      if (mounted.current && activeLoopId.current === loopId) {
        setBusy(null);
        refreshWorktree();
      }
    }
  };
  const runPaneActionRef = useRef(runPaneAction);
  runPaneActionRef.current = runPaneAction;
  const onMerge = useCallback(() => { if (mergeAction) void runPaneActionRef.current('merge', mergeAction); }, [mergeAction]);
  // MC-248: a conflict left over (the step stuck): 봇에게 충돌 해결 맡기기 starts the step again through the same merge.
  const onResolve = useCallback(() => { void runPaneActionRef.current('resolve', 'resolve'); }, []);
  const onCreatePr = useCallback(() => { void runPaneActionRef.current('pr', 'pr'); }, []);
  const onOpenChecks = useCallback(() => {
    window.dispatchEvent(new CustomEvent('mighty:open-git-workbench', {
      detail: { workspaceId: loop.workspaceId, paneId: loop.paneId, tab: 'checks' },
    }));
  }, [loop.paneId, loop.workspaceId]);
  const onOpenGit = useCallback(() => {
    window.dispatchEvent(new CustomEvent('mighty:open-git-workbench', {
      detail: { workspaceId: loop.workspaceId, paneId: null, tab: 'changes' },
    }));
  }, [loop.workspaceId]);
  const onOpenTasks = useCallback(() => {
    openMainProjectTasks(loop.workspaceId);
  }, [loop.workspaceId]);
  const onOpenWorkMap = useCallback(() => {
    openMainProjectWorkMap(loop.workspaceId, bridge);
  }, [bridge, loop.workspaceId]);
  // MC-467: the main workspace's agent is asked to release the way the project does; the host asks the person first.
  const onRequestRelease = useCallback(async () => {
    if (busy) return;
    const loopId = loop.id;
    setBusy('release');
    setError(null);
    try {
      const answer = await bridge.call<{ sent?: boolean; paneId?: string; title?: string } | null>('loopRequestRelease', { id: loopId });
      if (!mounted.current || activeLoopId.current !== loopId || !answer?.sent) return;
      setReleaseSaid(t('loop.ui.finish.releaseSent', { pane: sanitizeDisplayText(answer.title ?? '') }));
      // The pane is chosen in its workspace behind this report, so the person finds the run there when they go to it.
      if (answer.paneId) void bridge.call('selectSession', { id: answer.paneId }).catch(() => {});
    } catch (failure) {
      if (mounted.current && activeLoopId.current === loopId) {
        setError(failure instanceof Error ? failure.message : String(failure));
      }
    } finally {
      if (mounted.current && activeLoopId.current === loopId) setBusy(null);
    }
  }, [bridge, busy, loop.id, t]);

  const base = sanitizeDisplayText(baseBranch || 'main');
  const stepping = mergeStepActive(loop);
  const stepLine = mergeStepLine(loop, base, t);
  const mergeNote = report.review !== 'open' ? null
    : stepLine ? sanitizeDisplayText(stepLine)
      : offersResolve ? t('loop.ui.detail.conflict', { base })
        : mergeSaid ? t('loop.ui.detail.mergeRefused', { reason: sanitizeDisplayText(mergeSaid) }) : null;
  // 폐기 and 루프 완료 are one call: the host says what would be lost, if anything, and asks; the loop then moves to 완료 (MC-249).
  const onForget = useCallback(() => { void runActionRef.current('forget', 'loopComplete'); }, []);

  // Open clickable file references inside Markdown reports in the local editor (falling back to the main workspace after merge cleanup).
  const openReference = useCallback((target: ReferenceTarget) => {
    openLoopReference(loop, target, bridge, loopWorkspaceRemote);
  }, [bridge, loop.paneId, loop.workspaceId, loopWorkspaceRemote]);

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
  const discards = offers.has('loopComplete') && offersDiscard(loop, paneOpen);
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
  const localWorkspace = hasWorkspace && !loopWorkspaceRemote && offers.has('paneWorktreeAction');
  // MC-467: after the merge, the main project's tasks are read once: 메인 프로젝트 작업 실행 is offered only when one releases.
  const mergedHere = localWorkspace && report.review === 'merged';
  useEffect(() => {
    if (!mergedHere) return;
    const loopId = loop.id;
    void bridge.call<RepoTasksListResponse>('repoTasksList', { workspaceId: loop.workspaceId, paneId: null })
      .then((answer) => {
        if (mounted.current && activeLoopId.current === loopId) setReleaseTask(hasReleaseTask(answer?.tasks ?? []));
      }, () => {
        if (mounted.current && activeLoopId.current === loopId) setReleaseTask(false);
      });
  }, [bridge, loop.id, loop.workspaceId, mergedHere]);
  const showFallbackControl =
    labsHandoff
    && !finished
    && supportsLoopUsageLimitFallback(paneProvider)
    && localWorkspace;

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
    const loopId = loop.id;
    setBusy('fallback');
    setError(null);
    try {
      await bridge.call('loopSetUsageLimitFallback', { id: loopId, fallback: next ?? 'off' });
    } catch (failure) {
      if (mounted.current && activeLoopId.current === loopId) {
        setError(failure instanceof Error ? failure.message : String(failure));
      }
    } finally {
      if (mounted.current && activeLoopId.current === loopId) setBusy(null);
    }
  }, [bridge, loop.id]);

  const proposalWaits = waitingProposals(loop).length > 0;
  const proposalsCard = (
    <LoopProposalsCard
      key={'proposals-' + loop.id}
      loop={loop}
      disabled={busy !== null || Boolean(offers.off('loopProposalAnswer', loop.id))}
      answer={offers.has('loopProposalAnswer') ? (body) => bridge.call('loopProposalAnswer', { id: loop.id, ...body }) : null}
    />
  );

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
  const whyNow = useMemo(() => whyProgressNow(loop, t), [loop, t]);
  const agentNotes = loop.agentNotes ?? EMPTY_AGENT_NOTES;
  const checking = progressShown(loop) && (loop.progress?.checks?.length ?? 0) > 0;
  const judgements = loop.judgements ?? [];
  const latestJudgeUnavailable = judgements.length > 0 && noJudgement(judgements[judgements.length - 1]?.verdict)
    ? judgements[judgements.length - 1]
    : null;
  // MC-151: every turn in one line of time, the newest first.
  const { turns, looseJudgements } = report;
  const turnIndexByKey = useMemo(() => new Map(turns.map((turn, idx) => [turn.key, idx])), [turns]);
  const newest = useMemo(() => [...turns].reverse(), [turns]);
  const newestKey = newest[0]?.key ?? null;
  const runningKeys = useMemo(() => new Set(turns.filter((turn) => turn.running).map((turn) => turn.key)), [turns]);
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

  const handleToggleTurn = useCallback((turnKey: string) => {
    setOpenTurns((was) => ({
      ...was,
      [turnKey]: !(was[turnKey] ?? (runningKeys.has(turnKey) || turnKey === newestKey)),
    }));
  }, [newestKey, runningKeys]);

  const toggleAllTurns = () => {
    const nextOpen = !allShownOpen;
    setOpenTurns((was) => {
      const updated = { ...was };
      for (const turn of filteredNewest) updated[turn.key] = nextOpen;
      return updated;
    });
  };

  const turnsListRef = useRef<HTMLDivElement>(null);
  const turnKeyOf = useCallback((turn: (typeof filteredNewest)[number]) => turn.key, []);
  const estimateTurnHeight = useCallback((turn: (typeof filteredNewest)[number]) => (isTurnOpen(turn) ? 260 : 68), [isTurnOpen]);
  const turnsWindow = useVirtualList({
    items: filteredNewest,
    getKey: turnKeyOf,
    estimateHeight: estimateTurnHeight,
    rootRef: turnsListRef,
  });
  const turnsWindowRef = useRef(turnsWindow);
  turnsWindowRef.current = turnsWindow;
  const pendingJumpRef = useRef<string | null>(null);

  const scrollTurnIntoView = useCallback((key: string) => {
    const el = document.getElementById('loop-turn-' + key);
    el?.scrollIntoView({
      block: 'start',
      behavior: reducesMotion() ? 'auto' : 'smooth',
    });
  }, []);

  // When jumpTo had to clear the filter, run scrollToIndex after the unfiltered list renders.
  useEffect(() => {
    const key = pendingJumpRef.current;
    if (!key) return;
    const targetIndex = filteredNewest.findIndex((turn) => turn.key === key);
    if (targetIndex < 0) return;
    pendingJumpRef.current = null;
    if (turnsWindowRef.current.windowed) {
      turnsWindowRef.current.scrollToIndex(targetIndex, 'nearest');
    }
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(() => scrollTurnIntoView(key));
    else scrollTurnIntoView(key);
  }, [filteredNewest, activeFilter, scrollTurnIntoView]);

  const jumpTo = useCallback((key: string) => {
    const { activeFilter: curFilter, filteredNewest: curShown } = filterStateRef.current;
    const needsReset = curFilter !== 'all' && !curShown.some((turn) => turn.key === key);
    setOpenTurns((was) => (was[key] === true ? was : { ...was, [key]: true }));
    if (needsReset) {
      pendingJumpRef.current = key;
      setFilter('all');
      return;
    }
    const win = turnsWindowRef.current;
    if (win.windowed) {
      const targetIndex = curShown.findIndex((turn) => turn.key === key);
      if (targetIndex >= 0) win.scrollToIndex(targetIndex, 'nearest');
      if (typeof requestAnimationFrame === 'function') requestAnimationFrame(() => scrollTurnIntoView(key));
      else scrollTurnIntoView(key);
      return;
    }
    scrollTurnIntoView(key);
  }, [scrollTurnIntoView]);

  const safeTitle = sanitizeDisplayText(loop.title);

  return (
    <ReferenceContext.Provider value={loopWorkspaceRemote || !offers.has('openInEditor') ? null : openReference}>
      <section className="loop-detail" data-testid="loop-detail" data-loop-id={loop.id}>
        <header className="loop-detail-header">
          <div className="loop-detail-title-row">
            {offers.has('setSidebarCollapsed') && <SidebarToggle />}
            {loop.state === 'running'
              ? <StatusGlyph tone="run" size={14} />
              : <span className={'loop-dot tone-' + chip.tone} aria-hidden="true" />}
            <h2 className="loop-detail-title" title={safeTitle}>{safeTitle}</h2>
            <span className={'loop-state-chip tone-' + chip.tone} data-testid="loop-detail-state">
              {phaseLabel ? `${chip.label} · ${phaseLabel}` : chip.label}
            </span>
            <span className="spacer" />
            <div className="loop-detail-actions">
              {offers.has('auditCopy') && <button
                type="button"
                className={'loop-btn' + (copied ? ' copied' : '')}
                data-testid="loop-copy-report"
                disabled={copying}
                title={t('loop.ui.report.copyHelp')}
                onClick={() => void handleCopyReport()}
              >
                <Icon name={copied ? 'check' : 'copy'} size={12} weight={2} />
                <span aria-live="polite">{t(copied ? 'loop.ui.report.copied' : 'loop.ui.report.copy')}</span>
              </button>}
              {loop.state === 'running' && (
                <>
                  {loop.pausing ? (
                    <button type="button" className="loop-btn primary" data-testid="loop-resume" disabled={busy !== null || offers.off('loopResume', loop.id)}
                      title={t('loop.ui.action.resumeHelp')} onClick={() => void runAction('resume', 'loopResume')}>
                      {t('loop.ui.action.resume')}
                    </button>
                  ) : (
                    <button type="button" className="loop-btn" data-testid="loop-pause" disabled={busy !== null || offers.off('loopPause', loop.id)}
                      title={t('loop.ui.action.pauseHelp')} onClick={() => void runAction('pause', 'loopPause')}>
                      {t('loop.ui.action.pause')}
                    </button>
                  )}
                  <button type="button" className="loop-btn danger" data-testid="loop-stop" disabled={busy !== null || offers.off('loopStop', loop.id)}
                    title={t('loop.ui.action.stopHelp')} onClick={() => void runAction('stop', 'loopStop')}>
                    {t('loop.ui.action.stop')}
                  </button>
                </>
              )}
              {loop.state === 'paused' && (
                <>
                  <button type="button" className="loop-btn primary" data-testid="loop-resume" disabled={busy !== null || offers.off('loopResume', loop.id)}
                    title={t('loop.ui.action.resumeHelp')} onClick={() => void runAction('resume', 'loopResume')}>
                    {t('loop.ui.action.resume')}
                  </button>
                  <button type="button" className="loop-btn danger" data-testid="loop-stop" disabled={busy !== null || offers.off('loopStop', loop.id)}
                    title={t('loop.ui.action.stopHelp')} onClick={() => void runAction('stop', 'loopStop')}>
                    {t('loop.ui.action.stop')}
                  </button>
                </>
              )}
              {discards && loop.state !== 'passed' && discardButton}
              {/* MC-208: stopped by the person (or a turn that ended badly), fixed in the bot's pane: the loop goes on from here. */}
              {/* MC-456: one that used all its rounds runs again on the same bot and worktree, with as many rounds again. */}
              {loopContinues(loop, paneOpen) && offers.has('loopResume', loop.id) && (
                <button type="button" className="loop-btn primary" data-testid="loop-continue" disabled={busy !== null || botWorking}
                  title={botWorking ? t('loop.ui.action.continueBusy')
                    : loopRunsAgain(loop, paneOpen) ? t('loop.ui.action.rerunHelp', { n: roundsPerRun(loop) }) : t('loop.ui.action.continueHelp')}
                  onClick={() => void runAction('resume', 'loopResume')}>
                  <Icon name="play" size={12} weight={2.2} />
                  <span>{t(loopRunsAgain(loop, paneOpen) ? 'loop.ui.action.rerun' : 'loop.ui.action.continue')}</span>
                </button>
              )}
              {/* MC-231: a loop that passed is finished from the bar under its report; when discard already handles loop+bot deletion, avoid showing duplicate delete buttons. */}
              {finished && loop.state !== 'passed' && !discards && !loop.completedAt && offers.has('loopComplete') && (
                <button type="button" className="loop-btn" data-testid="loop-forget" disabled={busy !== null}
                  title={t('loop.ui.action.completeHelp')} onClick={() => void runAction('forget', 'loopComplete')}>
                  {t('loop.ui.action.complete')}
                </button>
              )}
              {/* MC-249: 병합 → 완료 → 삭제: only a completed loop is deleted. */}
              {loop.completedAt && offers.has('loopDelete') && (
                <button type="button" className="loop-btn danger" data-testid="loop-delete" disabled={busy !== null}
                  onClick={() => void runAction('delete', 'loopDelete')}>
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

            {loop.state === 'paused' && (
              <section className="loop-pause-guide" role="status" data-testid="loop-pause-guide">
                <div className="loop-pause-guide-head">
                  <Icon name="circle-pause" size={15} weight={2} className="tone-text-wait" />
                  <strong>{stopLabel || t('loop.ui.state.paused')}</strong>
                  <span className="spacer" />
                  {paneOpen && (
                    <button type="button" className="link-button" onClick={handleViewPane}>
                      {t('loop.ui.progress.openBot')} →
                    </button>
                  )}
                </div>
                <p className="loop-pause-guide-text">{t(pauseGuideKey(loop, showFallbackControl))}</p>
              </section>
            )}
            {/* MC-573: a proposal that waits stands first; once answered it is a part of the record. */}
            {proposalWaits && proposalsCard}

            {long && (
              <div className="loop-detail-long" role="status" data-testid="loop-detail-long">
                <span className="loop-dot tone-wait" aria-hidden="true" />
                <span>{t('loop.ui.long.banner', { time: formatMinutes(elapsed, t), set: formatMinutes(loop.limits.maxMinutes, t) })}</span>
              </div>
            )}
            {latestJudgeUnavailable?.reason && (
              <div className="loop-detail-long" role="status" data-testid="loop-judge-unavailable">
                <span className="loop-dot tone-wait" aria-hidden="true" />
                <span>{t('loop.ui.judge.title')} · {t('loop.ui.judge.unavailable')}: {sanitizeDisplayText(latestJudgeUnavailable.reason)}</span>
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

            {/* MC-274: a loop that failed or was stopped says why, with the criterion, command and output, and what to do. */}
            <LoopWhyStopped loop={loop} canRestart={hasWorkspace && !offers.off('loopStart')} />

            <LoopProgressCard loop={loop} liveRound={rounds?.live ?? null} whyNow={whyNow} onOpenBot={handleViewPane} />

            <LoopAgentNotesCard
              loopId={loop.id}
              notes={agentNotes}
              finished={finished}
              disabled={busy !== null || offers.off('loopAddNote', loop.id)}
              onError={setError}
            />

            {!proposalWaits && proposalsCard}

            {/* MC-526: what the loop taught waits here for the person. An older app gives a web client no such call, and a connected computer's loop has none. */}
            {finished && !loop.remote && offers.has('loopPointSave') && <LoopPointsCard key={loop.id} loop={loop} />}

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
                    {touched.map((file) => <span key={file} className="loop-guard-path">{sanitizeDisplayText(file)}</span>)}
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
                    const label = turnLabel(turn, loop, t);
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
              ) : turnsWindow.windowed ? (
                <div
                  ref={turnsListRef}
                  data-windowed="1"
                  data-total-count={filteredNewest.length}
                  style={{ paddingTop: turnsWindow.topPad, paddingBottom: turnsWindow.bottomPad, display: 'flex', flexDirection: 'column', gap: 'inherit' }}
                >
                  {turnsWindow.visibleItems.map(({ item: turn, key }) => {
                    const open = isTurnOpen(turn);
                    return (
                      <div key={key} data-vkey={key} ref={turnsWindow.observeRow}>
                        <LoopRoundCard
                          loop={loop}
                          turn={turn}
                          why={open ? whyTurn(loop, turns, turnIndexByKey.get(turn.key) ?? -1, t) : ''}
                          round={roundOf(rounds, turn)}
                          open={open}
                          now={turn.running ? now : 0}
                          onToggle={handleToggleTurn}
                          onReveal={viewInPane}
                        />
                      </div>
                    );
                  })}
                </div>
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
                      now={turn.running ? now : 0}
                      onToggle={handleToggleTurn}
                      onReveal={viewInPane}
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
        {/* A web client's loop from an app that does not tell its bot or guard cannot say how it is finished (MC-522). */}
        {loop.state === 'passed' && loop.guard && (
          <LoopFinishBar
            loop={loop}
            report={report}
            onViewPane={handleViewPane}
            onDiscard={discards ? onForget : undefined}
            busy={busy !== null}
            mergeAction={mergeAction}
            baseBranch={baseBranch}
            onMerge={onMerge}
            onResolve={offersResolve && !botWorking && !stepping ? onResolve : undefined}
            onCreatePr={report.review === 'open' && localWorkspace ? onCreatePr : undefined}
            onOpenChecks={report.review === 'open' && localWorkspace && paneOpen ? onOpenChecks : undefined}
            onOpenGit={localWorkspace ? onOpenGit : undefined}
            onOpenTasks={localWorkspace && releaseTask ? onOpenTasks : undefined}
            onRequestRelease={localWorkspace && report.review === 'merged' ? () => { void onRequestRelease(); } : undefined}
            releaseNote={releaseSaid ?? (releaseTask === false ? t('loop.ui.finish.noReleaseTask') : null)}
            merging={busy === 'merge'}
            onOpenWorkMap={hasWorkspace && offers.has('openWorkMap') ? onOpenWorkMap : undefined}
            mergeBlocked={botWorking || stepping}
            mergeNote={mergeNote}
            onCloseLoop={offers.has('loopComplete') ? onForget : undefined}
          />
        )}
      </section>
    </ReferenceContext.Provider>
  );
}
