import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AppState,
  KeyboardAvoidingView,
  Platform,
  Pressable,
  RefreshControl,
  ScrollView,
  StyleSheet,
  Text,
  View,
} from 'react-native';
import * as Clipboard from 'expo-clipboard';
import { Stack, router, useLocalSearchParams } from 'expo-router';
import { describeError, isAbortError } from '@/api/client';
import type {
  LoopVerb,
  MergeWarning,
  MobileLoop,
  MobileLoopAgentNote,
  MobileLoopRound,
  MobileLoopRounds,
  PaneWorktreeAction,
} from '@/api/types';
import {
  LoopAgentNotesCard,
  LoopCriteriaCard,
  LoopFinalReportSection,
  LoopFinishBar,
  LoopMetricCards,
  LoopOutcomeSummary,
  clockOf,
} from '@/components/loop-report';
import { LoopPointCard } from '@/components/loop-point';
import { LoopProposalsCard } from '@/components/loop-proposals';
import { JudgementCard, LoopRoundCard } from '@/components/loops';
import { LoopsPoller } from '@/components/loops-poller';
import { MergeChecksSheet } from '@/components/merge-checks-sheet';
import { ConfirmDialog } from '@/components/sheets';
import { StoredNote } from '@/components/stored-note';
import { StatusDot } from '@/components/status-dot';
import { Button, EmptyState, ErrorBanner, SegmentedControl } from '@/components/ui';
import { useCapabilities } from '@/hooks/use-capabilities';
import { useNow } from '@/hooks/use-now';
import { useShownCapabilities, useShownLoops, useShownState } from '@/hooks/use-stored';
import { hasCapability } from '@/lib/capabilities';
import { t } from '@/lib/i18n';
import {
  buildMobileLoopReport,
  filterTurns,
  formatMobileLoopReportMarkdown,
  isLongGoal,
  type TurnFilter,
} from '@/lib/loop-report';
import {
  checkProgressStateLabel,
  drivenMinutes,
  failedCriterionLabel,
  formatDurationMs,
  formatElapsed,
  formatMinutes,
  guardFlagWords,
  hasGuardFlags,
  isFinished,
  isTurning,
  judgeName,
  loopContinues,
  loopStages,
  offersDiscard,
  parseLoop,
  parseLoopRounds,
  pauseGuideKey,
  pauseReasonWords,
  phaseWords,
  planDone,
  progressWords,
  ranLong,
  roundOf,
  roundsKey,
  rowChip,
  sanitizeDisplayText,
  sinceMs,
  stageLabel,
  stopReasonWords,
  turnLabel,
  waitingProposals,
  mergeStepActive,
  whyProgressNow,
  whyTurn,
} from '@/lib/loops';
import { loopWhyStopped } from '@/lib/loop-stop';
import { mergeConfirmText, parseWarnings } from '@/lib/merge-checks';
import { useHostsStore } from '@/store/hosts';
import { useHostClient } from '@/store/live';
import { refreshLoops, useLoopsStore } from '@/store/loops';
import { showToast } from '@/store/toast';
import { layout, monoText, radius, spacing, toneColors, usePalette, useStyles, type Palette } from '@/theme';

const REFRESH_MS = 10_000;
const TURN_ROUNDS_MS = 4_000;
const EMPTY_NOTES: readonly MobileLoopAgentNote[] = [];

const CHECK_MARKS: Readonly<Record<string, string>> = { waiting: '◌', running: '▸', passed: '✓', failed: '✗' };

function LoopProgressSection({
  loop,
  liveRound,
  storedAt,
  onOpenBot,
}: {
  loop: MobileLoop;
  /** MC-545: the loop was kept from an earlier run, received then: its clock stands there. */
  storedAt?: number | undefined;
  liveRound: MobileLoopRound | null;
  onOpenBot?: () => void;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const progress = loop.progress;
  const clock = useNow(1_000, storedAt === undefined && loop.state === 'running' && Boolean(progress));
  const now = storedAt ?? clock;
  const words = progressWords(loop, t);
  if (!progress || !words) return null;
  const elapsed = sinceMs(progress.since, now);
  const stages = loopStages(loop);
  const whyNow = whyProgressNow(loop, t);
  const plan = planDone(liveRound);
  const planPct = plan.all > 0 ? Math.round((plan.done / plan.all) * 100) : 0;
  const activeStep =
    liveRound?.plan.find((s) => s.status === 'in_progress') ?? liveRound?.plan.find((s) => s.status === 'pending');

  return (
    <View style={styles.card} testID="loop-progress">
      <View style={styles.inlineRow}>
        <Text style={styles.sectionLabel}>{t('loop.ui.progress.title')}</Text>
        <View style={styles.spacer} />
        {onOpenBot && loop.paneOpen ? (
          <Pressable accessibilityRole="button" onPress={onOpenBot}>
            <Text style={styles.linkText}>{t('loop.ui.progress.openBot')} →</Text>
          </Pressable>
        ) : null}
      </View>
      <View style={styles.chipWrap}>
        {stages.map(({ stage, at }) => {
          const bg = at === 'now' ? palette.runSoft : at === 'done' ? palette.doneSoft : palette.surfaceRaised;
          const ink = at === 'now' ? palette.accent : at === 'done' ? palette.success : palette.textMuted;
          return (
            <View key={stage} style={[styles.pill, { backgroundColor: bg }]}>
              <Text style={[styles.pillText, { color: ink }]}>
                {at === 'done' ? `✓ ${stageLabel(stage, t)}` : stageLabel(stage, t)}
              </Text>
            </View>
          );
        })}
      </View>
      <View style={styles.inlineRow}>
        <StatusDot tone="run" />
        <Text style={styles.progressWords}>{words}</Text>
        <View style={styles.spacer} />
        {elapsed !== null ? (
          <Text style={styles.metaText}>{t('loop.ui.progress.for', { time: formatElapsed(elapsed, t) })}</Text>
        ) : null}
      </View>
      {whyNow ? (
        <View style={styles.infoBox}>
          <Text style={styles.sectionLabel}>{t('loop.ui.progress.whyLabel')}</Text>
          <Text style={styles.infoText}>{sanitizeDisplayText(whyNow)}</Text>
        </View>
      ) : null}
      {activeStep ? (
        <View style={styles.infoBox}>
          <View style={styles.inlineRow}>
            <Text style={styles.sectionLabel}>{t('loop.ui.progress.activeStep')}</Text>
            <View style={styles.spacer} />
            {plan.all > 0 ? (
              <Text style={styles.monoLine}>
                {plan.done}/{plan.all}
              </Text>
            ) : null}
          </View>
          {plan.all > 0 ? (
            <View style={styles.meterTrack}>
              <View style={[styles.meterFill, { backgroundColor: palette.accent, width: `${planPct}%` }]} />
            </View>
          ) : null}
          <Text style={styles.infoText}>{sanitizeDisplayText(activeStep.text)}</Text>
        </View>
      ) : null}
      {(progress.checks ?? []).length > 0 ? (
        <View style={styles.listGap}>
          {(progress.checks ?? []).map((check) => {
            const running = check.state === 'running';
            const ms = running ? sinceMs(check.startedAt, now) : null;
            const time = ms !== null ? formatElapsed(ms, t) : (formatDurationMs(check.durationMs) ?? '');
            const markColor =
              check.state === 'passed'
                ? palette.success
                : check.state === 'failed'
                  ? palette.danger
                  : running
                    ? palette.accent
                    : palette.textFaint;
            return (
              <View key={check.id} style={styles.checkRow}>
                <Text style={[styles.checkMark, { color: markColor }]}>{CHECK_MARKS[check.state] ?? '◌'}</Text>
                <View style={styles.checkBody}>
                  <View style={styles.inlineRow}>
                    <Text style={styles.checkName}>{failedCriterionLabel(check.id, loop.criteria)}</Text>
                    <Text style={styles.metaText}>{checkProgressStateLabel(check.state, t)}</Text>
                    <View style={styles.spacer} />
                    {time ? <Text style={styles.metaText}>{time}</Text> : null}
                  </View>
                  {running && check.line ? (
                    <Text numberOfLines={2} style={styles.monoLine}>
                      {sanitizeDisplayText(check.line)}
                    </Text>
                  ) : null}
                  {check.state === 'failed' && check.summary ? (
                    <Text numberOfLines={2} style={styles.metaText}>
                      {sanitizeDisplayText(check.summary)}
                    </Text>
                  ) : null}
                </View>
              </View>
            );
          })}
        </View>
      ) : null}
    </View>
  );
}

/**
 * Full mobile loop screen mirroring desktop LoopDetail: verdict hero & final report, copy-to-Markdown,
 * pause/warning banners, live progress & why, interactive peer agent notes, 5-tile KPI scorecard,
 * sorted verification matrix, guard, consolidated outcome summary (judge/lenses/aggregated files),
 * interactive turn timeline (filter + expand all + horizontal turn strip + inverted-pyramid cards),
 * and post-pass 3-step finish bar (merge, checks, resolve conflict, handoff, close/discard).
 */
export default function LoopDetailScreen() {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const { hostId, loopId } = useLocalSearchParams<{ hostId: string; loopId: string }>();
  const host = useHostsStore((state) => state.hosts.find((entry) => entry.id === hostId));
  const { state, storedAt: listStoredAt } = useShownState(hostId);
  const connection = useHostClient(hostId);
  const entry = useShownLoops(hostId);
  // MC-545: a loop kept from an earlier run is read only: nothing is asked of the computer until it says how the loop stands now.
  const storedAt = entry?.storedAt;
  const client = storedAt === undefined ? connection : undefined;
  const capabilities = useShownCapabilities(hostId, useCapabilities(hostId, connection));
  const applyRecord = useLoopsStore((store) => store.applyRecord);
  const loop = entry?.data?.loops.find((item) => item.id === loopId);
  const hostName = state?.hostName || host?.name || '';
  // A pane list still from an earlier run says nothing about what a live loop's merge may do.
  const listed = storedAt === undefined && listStoredAt !== undefined ? undefined : state;
  const paneSession = loop ? listed?.sessions.find((s) => s.id === loop.paneId) : undefined;
  const activeProvider = paneSession?.provider;
  const botWorking = paneSession?.status === 'running';
  // MC-248 parity: while the merge step runs (resolve, check, repair, merge) the host merges by itself; a hand merge would race it.
  const stepping = loop ? mergeStepActive(loop) : false;
  const worktree = paneSession?.worktree;
  // MC-293: a loop that runs on a computer this one is connected to is shown here as that computer last sent it, without controls.
  const readOnly = loop?.readOnly === true;
  const canControl = !readOnly && hasCapability(capabilities, 'loopControl');
  // MC-573: an older computer takes no answer to a proposal.
  const canPropose = canControl && hasCapability(capabilities, 'loopProposals');
  // MC-578: nor to what a finished loop taught.
  const canImprove = canControl && hasCapability(capabilities, 'loopImprove');
  const canCheck = !readOnly && hasCapability(capabilities, 'mergeChecks');
  const canWorkMap = !readOnly && hasCapability(capabilities, 'workMap');
  const canFiles = !readOnly && hasCapability(capabilities, 'files');

  const [busy, setBusy] = useState<LoopVerb | 'forget' | 'discard' | 'merge' | 'resolve' | null>(null);
  const [confirmStop, setConfirmStop] = useState(false);
  const [confirmForget, setConfirmForget] = useState<'forget' | 'discard' | null>(null);
  const [checksOpen, setChecksOpen] = useState(false);
  const [mergeSaid, setMergeSaid] = useState<string | null>(null);
  const [resolveSent, setResolveSent] = useState(false);
  const [warnedMerge, setWarnedMerge] = useState<{ action: PaneWorktreeAction; warnings: MergeWarning[] } | null>(null);
  const [rounds, setRounds] = useState<MobileLoopRounds | null>(null);
  const [roundsLoading, setRoundsLoading] = useState(false);
  const [roundsError, setRoundsError] = useState<string | null>(null);
  const [pulling, setPulling] = useState(false);
  const [goalExpanded, setGoalExpanded] = useState(false);
  const [copied, setCopied] = useState(false);
  const [filter, setFilter] = useState<TurnFilter>('all');
  const [openTurns, setOpenTurns] = useState<Record<string, boolean>>({});

  const scrollRef = useRef<ScrollView | null>(null);
  const timelineY = useRef(0);
  const turnListY = useRef(0);
  const turnOffsets = useRef<Record<string, number>>({});
  const pendingJump = useRef<string | null>(null);
  const mountedRef = useRef(true);
  const activeTargetRef = useRef({ hostId, loopId });
  activeTargetRef.current = { hostId, loopId };
  const copiedTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const roundsAbort = useRef<AbortController | null>(null);
  const roundsInFlight = useRef(false);
  const refreshedWorktreeRef = useRef<{ client: unknown; paneId: string } | null>(null);
  const clock = useNow(15_000, storedAt === undefined && loop?.state === 'running');
  const now = storedAt ?? clock;

  const key = loop ? roundsKey(loop) : '';
  const liveTurn = loop ? isTurning(loop) : false;
  const finished = loop ? isFinished(loop) : false;
  // Right under the pause it explains while one waits; with the other cards once answered.
  const proposing = loop ? waitingProposals(loop).length > 0 : false;

  const fetchRounds = useCallback(
    (force = false) => {
      if (!client || !loopId || readOnly) return;
      if (roundsInFlight.current && !force) return;
      roundsAbort.current?.abort();
      const controller = new AbortController();
      roundsAbort.current = controller;
      roundsInFlight.current = true;
      setRoundsLoading(true);
      client
        .loopRounds(loopId, controller.signal)
        .then((raw) => {
          if (!controller.signal.aborted) {
            setRounds(parseLoopRounds(raw));
            setRoundsError(null);
          }
        })
        .catch((error: unknown) => {
          if (controller.signal.aborted || isAbortError(error)) return;
          setRoundsError(describeError(error));
        })
        .finally(() => {
          if (roundsAbort.current === controller) roundsInFlight.current = false;
          if (!controller.signal.aborted) setRoundsLoading(false);
        });
    },
    [client, loopId, readOnly],
  );

  useEffect(() => {
    setRounds(null);
    setRoundsError(null);
    setPulling(false);
    setGoalExpanded(false);
    setCopied(false);
    setFilter('all');
    setOpenTurns({});
    setMergeSaid(null);
    setResolveSent(false);
    setWarnedMerge(null);
    setConfirmForget(null);
    setChecksOpen(false);
    turnListY.current = 0;
    turnOffsets.current = {};
    pendingJump.current = null;
    refreshedWorktreeRef.current = null;
    if (copiedTimer.current) {
      clearTimeout(copiedTimer.current);
      copiedTimer.current = null;
    }
  }, [hostId, loopId]);

  useEffect(() => {
    if (pulling && entry?.loading !== true && !roundsLoading) setPulling(false);
  }, [entry?.loading, pulling, roundsLoading]);

  useEffect(() => {
    if (!loop) return;
    fetchRounds(true);
  }, [fetchRounds, key, Boolean(loop)]);

  useEffect(() => {
    if (!liveTurn) return undefined;
    let active = AppState.currentState === 'active';
    const timer = setInterval(() => {
      if (active) fetchRounds(false);
    }, TURN_ROUNDS_MS);
    const sub = AppState.addEventListener('change', (nextState) => {
      const wasActive = active;
      active = nextState === 'active';
      if (active && !wasActive) fetchRounds(false);
    });
    return () => {
      clearInterval(timer);
      sub.remove();
    };
  }, [fetchRounds, liveTurn]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      roundsAbort.current?.abort();
      if (copiedTimer.current) clearTimeout(copiedTimer.current);
    };
  }, []);

  const report = useMemo(
    () => (loop ? buildMobileLoopReport(loop, rounds, Boolean(loop.paneOpen)) : null),
    [loop, rounds],
  );

  // Refresh worktree counts once per (client, paneId) when a passed loop awaits merge so merge vs commitMerge is accurate.
  const reviewState = report?.review ?? null;
  const loopPaneId = loop?.paneId;
  const hasWorktreeCounts = worktree?.ahead !== undefined || worktree?.changed !== undefined;
  const hasWorktree = Boolean(worktree);
  useEffect(() => {
    if (!client?.paneWorktree || reviewState !== 'open' || !loopPaneId || !hasWorktree || botWorking || hasWorktreeCounts) {
      return undefined;
    }
    const prev = refreshedWorktreeRef.current;
    if (prev && prev.client === client && prev.paneId === loopPaneId) return undefined;
    refreshedWorktreeRef.current = { client, paneId: loopPaneId };
    const controller = new AbortController();
    client.paneWorktree(loopPaneId, 'refresh', controller.signal).catch(() => undefined);
    return () => controller.abort();
  }, [botWorking, client, hasWorktree, hasWorktreeCounts, loopPaneId, reviewState]);

  const isCurrentTarget = (targetHostId: string, targetLoopId: string) =>
    mountedRef.current && activeTargetRef.current.hostId === targetHostId && activeTargetRef.current.loopId === targetLoopId;

  const runAction = (verb: LoopVerb) => {
    if (!client || !hostId || !loop || busy) return;
    const targetHostId = hostId;
    const targetLoopId = loop.id;
    setBusy(verb);
    client
      .loopAction(targetLoopId, verb)
      .then((raw) => {
        const parsed = parseLoop(raw);
        if (parsed) applyRecord(targetHostId, parsed);
        const toastKey =
          verb === 'pause'
            ? 'phone.loops.toast.paused'
            : verb === 'resume'
              ? 'phone.loops.toast.resumed'
              : 'phone.loops.toast.stopped';
        showToast(t(toastKey), 'success');
      })
      .catch((error: unknown) => showToast(describeError(error), 'error'))
      .finally(() => {
        if (isCurrentTarget(targetHostId, targetLoopId)) {
          setBusy(null);
          setConfirmStop(false);
        }
        refreshLoops(targetHostId);
      });
  };

  // MC-573, MC-578: the person's word on a proposed improvement or on what the loop taught; the card shows what went wrong.
  const keepAnswer = async (sent: Promise<MobileLoop>) => {
    if (!hostId) return;
    try {
      const parsed = parseLoop(await sent);
      if (parsed) applyRecord(hostId, parsed);
    } finally {
      refreshLoops(hostId);
    }
  };

  const proposalsCard = loop ? (
    <LoopProposalsCard loop={loop} disabled={busy !== null} answer={canPropose && client ? (said) => keepAnswer(client.loopProposal(loop.id, said)) : null} />
  ) : null;

  const runForget = (discard: boolean) => {
    if (!client || !hostId || !loop || busy) return;
    const targetHostId = hostId;
    const targetLoopId = loop.id;
    setBusy(discard ? 'discard' : 'forget');
    client
      .loopForget(targetLoopId, discard)
      .then(() => {
        // MC-249: the host completes the loop (루프 완료); its record stays in the 완료 group until deleted on the desktop.
        refreshLoops(targetHostId);
        showToast(t('phone.loops.toast.forgotten'), 'success');
        if (isCurrentTarget(targetHostId, targetLoopId)) {
          if (router.canGoBack()) router.back();
          else router.replace('/loops');
        }
      })
      .catch((error: unknown) => showToast(describeError(error), 'error'))
      .finally(() => {
        if (isCurrentTarget(targetHostId, targetLoopId)) {
          setBusy(null);
          setConfirmForget(null);
        }
        refreshLoops(targetHostId);
      });
  };

  const runWorktreeAction = useCallback(
    async (action: PaneWorktreeAction, confirmed = false) => {
      if (!client || !hostId || !loop?.paneId || busy) return;
      const targetHostId = hostId;
      const targetLoopId = loop.id;
      setBusy(action === 'resolveConflict' ? 'resolve' : 'merge');
      setMergeSaid(null);
      try {
        const result = await client.paneWorktree(loop.paneId, action, undefined, confirmed);
        const warnings = parseWarnings(result.confirm?.warnings);
        if (!result.done && result.confirm && warnings.length > 0) {
          if (isCurrentTarget(targetHostId, targetLoopId)) setWarnedMerge({ action, warnings });
          return;
        }
        const feedback = result.message || (!result.done ? t('phone.error.unknown') : '');
        if (feedback) {
          if (!result.done && isCurrentTarget(targetHostId, targetLoopId)) setMergeSaid(feedback);
          showToast(feedback, result.done ? 'success' : 'error');
        }
        if (isCurrentTarget(targetHostId, targetLoopId)) {
          setResolveSent(action === 'resolveConflict' && result.done);
        }
      } catch (error: unknown) {
        const message = describeError(error);
        if (isCurrentTarget(targetHostId, targetLoopId)) setMergeSaid(message);
        showToast(message, 'error');
      } finally {
        if (isCurrentTarget(targetHostId, targetLoopId)) setBusy(null);
        refreshLoops(targetHostId);
      }
    },
    [busy, client, hostId, loop?.id, loop?.paneId],
  );

  const handleSendNote = useCallback(
    async (noteText: string) => {
      if (!client || !hostId || !loop) {
        throw new Error(t('phone.error.unknown'));
      }
      const raw = await client.loopAddNote(loop.id, noteText);
      const parsed = parseLoop(raw);
      if (parsed) applyRecord(hostId, parsed);
      showToast(t('phone.loops.toast.noteSent'), 'success');
      refreshLoops(hostId);
    },
    [applyRecord, client, hostId, loop],
  );

  const handleCopyReport = useCallback(async () => {
    if (!loop) return;
    try {
      const md = formatMobileLoopReportMarkdown(loop, rounds, t, {
        now,
        paneOpen: Boolean(loop.paneOpen),
        branch: loop.branch ?? worktree?.branch ?? null,
      });
      await Clipboard.setStringAsync(md);
      setCopied(true);
      showToast(t('phone.loops.toast.copied'), 'success');
      if (copiedTimer.current) clearTimeout(copiedTimer.current);
      copiedTimer.current = setTimeout(() => {
        copiedTimer.current = null;
        setCopied(false);
      }, 2000);
    } catch (error: unknown) {
      showToast(describeError(error), 'error');
    }
  }, [loop, now, rounds, worktree?.branch]);

  const turns = report?.turns ?? [];
  const loose = report?.looseJudgements ?? [];
  const turnIndexByKey = useMemo(() => new Map(turns.map((turn, idx) => [turn.key, idx])), [turns]);
  const newest = useMemo(() => [...turns].reverse(), [turns]);
  const newestKey = newest[0]?.key ?? null;
  const runningKeys = useMemo(() => new Set(turns.filter((turn) => turn.running).map((turn) => turn.key)), [turns]);

  const showFilters = Boolean(report && turns.length > 1 && (report.issueTurnCount > 0 || report.improvementTurnCount > 0));
  const activeFilter: TurnFilter =
    !showFilters ||
    !report ||
    (filter === 'issues' && report.issueTurnCount === 0) ||
    (filter === 'improvements' && report.improvementTurnCount === 0)
      ? 'all'
      : filter;
  const filteredNewest = useMemo(() => filterTurns(newest, activeFilter), [activeFilter, newest]);

  const isTurnOpen = useCallback(
    (turnKey: string) => openTurns[turnKey] ?? (runningKeys.has(turnKey) || turnKey === newestKey),
    [newestKey, openTurns, runningKeys],
  );
  const allShownOpen = filteredNewest.length > 0 && filteredNewest.every((turn) => isTurnOpen(turn.key));

  const handleToggleTurn = useCallback(
    (turnKey: string) => {
      setOpenTurns((prev) => ({
        ...prev,
        [turnKey]: !(prev[turnKey] ?? (runningKeys.has(turnKey) || turnKey === newestKey)),
      }));
    },
    [newestKey, runningKeys],
  );

  const toggleAllTurns = useCallback(() => {
    const nextOpen = !allShownOpen;
    setOpenTurns((prev) => {
      const updated = { ...prev };
      for (const turn of filteredNewest) updated[turn.key] = nextOpen;
      return updated;
    });
  }, [allShownOpen, filteredNewest]);

  const activeFilterRef = useRef<TurnFilter>(activeFilter);
  activeFilterRef.current = activeFilter;
  const filteredNewestRef = useRef(filteredNewest);
  filteredNewestRef.current = filteredNewest;

  useEffect(() => {
    turnOffsets.current = {};
  }, [activeFilter]);

  const scrollToTurnOffset = useCallback((offsetY: number) => {
    scrollRef.current?.scrollTo({
      y: Math.max(0, timelineY.current + turnListY.current + offsetY - spacing.lg),
      animated: true,
    });
  }, []);

  const jumpToTurn = useCallback(
    (turnKey: string) => {
      const hiddenByFilter =
        activeFilterRef.current !== 'all' && !filteredNewestRef.current.some((turn) => turn.key === turnKey);
      setOpenTurns((prev) => (prev[turnKey] === true ? prev : { ...prev, [turnKey]: true }));
      if (hiddenByFilter) {
        pendingJump.current = turnKey;
        setFilter('all');
        return;
      }
      const offset = turnOffsets.current[turnKey];
      if (offset !== undefined) {
        pendingJump.current = null;
        scrollToTurnOffset(offset);
      } else {
        pendingJump.current = turnKey;
      }
    },
    [scrollToTurnOffset],
  );

  const openBotPane = useCallback(() => {
    if (hostId && loop?.paneId) {
      router.push(`/host/${encodeURIComponent(hostId)}/session/${encodeURIComponent(loop.paneId)}`);
    }
  }, [hostId, loop?.paneId]);

  const openFile = useCallback(
    (filePath: string, runId?: string | null) => {
      if (!hostId || !loop?.workspaceId || !canFiles) return;
      router.push({
        pathname: '/host/[hostId]/workspace/[workspaceId]/file',
        params: {
          hostId,
          workspaceId: loop.workspaceId,
          path: filePath,
          ...(loop.paneOpen && loop.paneId ? { session: loop.paneId } : {}),
          ...(runId ? { run: runId } : {}),
        },
      });
    },
    [canFiles, hostId, loop?.paneId, loop?.paneOpen, loop?.workspaceId],
  );

  const openWorkMap = useCallback(() => {
    if (hostId && loop?.workspaceId) {
      router.push(`/host/${encodeURIComponent(hostId)}/workspace/${encodeURIComponent(loop.workspaceId)}/workmap`);
    }
  }, [hostId, loop?.workspaceId]);

  const openFilesList = useCallback(() => {
    if (hostId && loop?.workspaceId) {
      router.push(`/host/${encodeURIComponent(hostId)}/workspace/${encodeURIComponent(loop.workspaceId)}/files`);
    }
  }, [hostId, loop?.workspaceId]);

  const openMergeChecks = useCallback(() => setChecksOpen(true), []);
  const requestDiscard = useCallback(() => setConfirmForget('discard'), []);
  const requestCloseLoop = useCallback(() => setConfirmForget('forget'), []);
  const handleResolveConflict = useCallback(() => {
    void runWorktreeAction('resolveConflict');
  }, [runWorktreeAction]);

  const mergeAction: 'merge' | 'commitMerge' | null =
    report?.review === 'open' && worktree && !worktree.busy
      ? (worktree.changed ?? 0) > 0
        ? 'commitMerge'
        : worktree.ahead === undefined || worktree.ahead > 0
          ? 'merge'
          : null
      : null;

  const handleMerge = useCallback(() => {
    if (mergeAction) void runWorktreeAction(mergeAction);
  }, [mergeAction, runWorktreeAction]);

  if (!hostId || !host) {
    return <EmptyState title={t('phone.workspaces.hostNotFound.title')} icon="hosts" />;
  }

  const chip = loop ? rowChip(loop, Boolean(loop.paneOpen), t) : null;
  const chipColors = chip ? toneColors(palette, chip.tone) : null;
  const elapsed = loop ? drivenMinutes(loop, now) : 0;
  const long = loop ? ranLong(loop, now) : false;
  const phaseLabel = loop?.state === 'running' ? phaseWords(loop.phase, t) : '';
  const stopLabel = loop ? pauseReasonWords(loop, t) || stopReasonWords(loop.stopReason, t) : '';
  // MC-274: a loop that failed or was stopped says why in a sentence, and what to do.
  const whyStopped = loop ? loopWhyStopped(loop, t) : null;
  const showReasonChip =
    Boolean(stopLabel) && !(loop?.state === 'passed' && loop?.stopReason === 'passed' && !loop?.pauseReason);
  const guardFlags = loop?.guard?.flags ?? [];
  const touched = loop?.guard?.touched ?? [];
  const showGuardCard = loop ? hasGuardFlags(loop) || touched.length > 0 : false;
  const judgements = loop?.judgements ?? [];
  const latestJudgeUnavailable =
    judgements.length > 0 && judgements[judgements.length - 1]?.verdict === 'unavailable'
      ? judgements[judgements.length - 1]!
      : null;
  const switchedFromLabel = loop?.switchedFromProvider ? judgeName(loop.switchedFromProvider) : null;
  const activeAgentLabel = activeProvider ? judgeName(activeProvider) : null;
  const agentNotes = loop?.agentNotes ?? EMPTY_NOTES;
  const checking = Boolean(loop && loop.state === 'running' && (loop.progress?.checks?.length ?? 0) > 0);
  const longGoal = loop ? isLongGoal(loop.goal) : false;
  const startClock = clockOf(loop?.startedAt);
  const endClock = clockOf(loop?.finishedAt);
  const discards = loop ? offersDiscard(loop, Boolean(loop.paneOpen)) : false;
  const continues = loop ? loopContinues(loop, Boolean(loop.paneOpen)) : false;
  const baseBranch = loop?.mergedBaseBranch || loop?.baseBranch || worktree?.base || undefined;
  const offersResolve = Boolean(
    report?.review === 'open' &&
      worktree?.conflict &&
      !worktree.busy &&
      !botWorking &&
      (worktree.ahead === undefined || worktree.ahead > 0 || (worktree.changed ?? 0) > 0),
  );
  const base = sanitizeDisplayText(baseBranch || 'main');
  const mergeNote =
    report?.review !== 'open'
      ? null
      : botWorking && resolveSent
        ? t('loop.ui.merge.chip')
        : offersResolve
          ? t('loop.ui.detail.conflict', { base })
          : mergeSaid
            ? t('loop.ui.detail.mergeRefused', { reason: sanitizeDisplayText(mergeSaid) })
            : null;

  const filterOptions: { id: TurnFilter; label: string }[] = report
    ? [
        { id: 'all', label: t('loop.ui.report.filter.all') },
        ...(report.issueTurnCount > 0
          ? [{ id: 'issues' as const, label: `${t('loop.ui.report.filter.issues')} (${report.issueTurnCount})` }]
          : []),
        ...(report.improvementTurnCount > 0
          ? [
              {
                id: 'improvements' as const,
                label: `${t('loop.ui.report.filter.improvements')} (${report.improvementTurnCount})`,
              },
            ]
          : []),
      ]
    : [];

  return (
    <>
      <Stack.Screen options={{ title: loop ? sanitizeDisplayText(loop.title) : t('loop.ui.tab') }} />
      {!loop || !finished ? <LoopsPoller hostId={hostId} everyMs={REFRESH_MS} /> : null}
      <KeyboardAvoidingView
        testID="loop-detail-keyboard"
        style={styles.screen}
        behavior={Platform.OS === 'ios' ? 'padding' : undefined}
      >
        <ScrollView
          ref={scrollRef}
          style={styles.screen}
          contentContainerStyle={styles.content}
          keyboardShouldPersistTaps="handled"
          keyboardDismissMode="on-drag"
          refreshControl={
          <RefreshControl
            refreshing={pulling}
            tintColor={palette.accent}
            onRefresh={() => {
              setPulling(true);
              refreshLoops(hostId);
              fetchRounds(true);
            }}
          />
        }
      >
        {entry?.unsupported ? (
          <Text style={styles.note}>{t('phone.loops.update', { host: hostName })}</Text>
        ) : !loop || !report ? (
          entry?.data ? (
            <EmptyState title={t('phone.loops.gone')} icon="loops" />
          ) : entry?.error ? (
            <ErrorBanner message={entry.error} />
          ) : (
            <Text style={styles.note}>{t('phone.loops.loading')}</Text>
          )
        ) : (
          <>
            <View style={styles.card} testID="loop-report-hero">
              {finished ? <Text style={styles.sectionLabel}>{t('loop.ui.final.title')}</Text> : null}
              <View style={styles.headRow}>
                <StatusDot tone={chip!.tone} />
                <Text style={styles.title}>{sanitizeDisplayText(loop.title)}</Text>
              </View>

              <Text style={styles.headline}>{t(report.headlineKey)}</Text>

              <View style={styles.chipWrap}>
                <View style={[styles.pill, { backgroundColor: chipColors!.soft }]}>
                  <Text style={[styles.pillText, { color: chipColors!.ink }]}>
                    {phaseLabel ? `${chip!.label} · ${phaseLabel}` : chip!.label}
                  </Text>
                </View>
                {showReasonChip ? (
                  <View style={[styles.pill, { backgroundColor: chipColors!.soft }]}>
                    <Text style={[styles.pillText, { color: chipColors!.ink }]}>{stopLabel}</Text>
                  </View>
                ) : null}
              </View>

              <View style={styles.chipWrap}>
                {loop.bot || paneSession?.title ? (
                  loop.paneOpen && loop.paneId ? (
                    <Pressable
                      accessibilityRole="button"
                      onPress={openBotPane}
                      style={({ pressed }) => [styles.metaPillInteractive, pressed && styles.pressedSoft]}
                    >
                      <Text style={styles.metaPillLink}>
                        {loop.bot
                          ? t('loop.ui.detail.bot', { bot: sanitizeDisplayText(loop.bot) })
                          : t('loop.ui.detail.pane', { pane: sanitizeDisplayText(paneSession?.title ?? '') })}
                      </Text>
                    </Pressable>
                  ) : (
                    <View style={styles.metaPill}>
                      <Text style={styles.metaPillText}>
                        {loop.bot
                          ? t('loop.ui.detail.bot', { bot: sanitizeDisplayText(loop.bot) })
                          : t('loop.ui.detail.pane', { pane: sanitizeDisplayText(paneSession?.title ?? '') })}
                      </Text>
                    </View>
                  )
                ) : null}
                {loop.workspace ? (
                  <View style={styles.metaPill}>
                    <Text style={styles.metaPillText}>{sanitizeDisplayText(loop.workspace)}</Text>
                  </View>
                ) : null}
                {hostName ? (
                  <View style={styles.metaPill}>
                    <Text style={styles.metaPillText}>{hostName}</Text>
                  </View>
                ) : null}
                {loop.branch ? (
                  <View style={styles.metaPill}>
                    <Text style={styles.metaPillMono}>
                      {t('loop.ui.detail.branch', { branch: sanitizeDisplayText(loop.branch) })}
                    </Text>
                  </View>
                ) : null}
                {loop.baseCommit ? (
                  <View style={styles.metaPill}>
                    <Text style={styles.metaPillMono}>
                      {t('loop.ui.detail.baseCommit', { sha: loop.baseCommit.slice(0, 7) })}
                    </Text>
                  </View>
                ) : null}
                {startClock ? (
                  <View style={styles.metaPill}>
                    <Text style={styles.metaPillText}>
                      {endClock ? `${startClock} → ${endClock}` : t('loop.ui.timeline.started', { at: startClock })}
                    </Text>
                  </View>
                ) : null}
              </View>

              {loop.goal.trim().length > 0 ? (
                <View style={styles.infoBox}>
                  <Text style={styles.sectionLabel}>
                    {t(finished ? 'loop.ui.final.goal' : 'loop.ui.report.goalLabel')}
                  </Text>
                  <Text numberOfLines={longGoal && !goalExpanded ? 3 : undefined} style={styles.goal}>
                    {sanitizeDisplayText(loop.goal)}
                  </Text>
                  {longGoal ? (
                    <Pressable accessibilityRole="button" onPress={() => setGoalExpanded((open) => !open)}>
                      <Text style={styles.linkText}>
                        {t(goalExpanded ? 'loop.ui.report.goalLess' : 'loop.ui.report.goalMore')}
                      </Text>
                    </Pressable>
                  ) : null}
                </View>
              ) : null}

              {report.review ? (
                <View style={styles.reviewRow}>
                  {report.review === 'merged' ? <StatusDot tone="done" /> : null}
                  <Text style={styles.meta}>
                    {report.review === 'open'
                      ? t('loop.ui.detail.review')
                      : report.review === 'merged'
                        ? loop.mergedBaseBranch
                          ? `${t('loop.ui.detail.merged', { sha: sanitizeDisplayText((loop.mergedCommit ?? '').slice(0, 8)) })} · ${sanitizeDisplayText(loop.mergedBaseBranch)}`
                          : t('loop.ui.detail.merged', { sha: sanitizeDisplayText((loop.mergedCommit ?? '').slice(0, 8)) })
                        : t('loop.ui.detail.reviewClosed')}
                  </Text>
                </View>
              ) : null}

              {entry?.error ? <ErrorBanner message={entry.error} /> : null}
              <StoredNote at={storedAt} />
              {readOnly ? (
                <Text style={styles.note} testID="loop-remote-read-only">
                  {t('phone.loops.remoteReadOnly', { computer: sanitizeDisplayText(loop.computer ?? '') })}
                </Text>
              ) : null}

              <View style={styles.actions}>
                <Button
                  compact
                  label={t(copied ? 'loop.ui.report.copied' : 'loop.ui.report.copy')}
                  onPress={() => void handleCopyReport()}
                />
                {!readOnly && loop.state === 'running' ? (
                  loop.pausing ? (
                    <Button
                      compact
                      tone="primary"
                      label={t('loop.ui.action.resume')}
                      busy={busy === 'resume'}
                      disabled={!client || busy !== null}
                      onPress={() => runAction('resume')}
                    />
                  ) : (
                    <Button
                      compact
                      label={t('loop.ui.action.pause')}
                      busy={busy === 'pause'}
                      disabled={!client || busy !== null}
                      onPress={() => runAction('pause')}
                    />
                  )
                ) : null}
                {!readOnly && loop.state === 'paused' ? (
                  <Button
                    compact
                    tone="primary"
                    label={t('loop.ui.action.resume')}
                    busy={busy === 'resume'}
                    disabled={!client || busy !== null}
                    onPress={() => runAction('resume')}
                  />
                ) : null}
                {!readOnly && (loop.state === 'running' || loop.state === 'paused') ? (
                  <Button
                    compact
                    tone="danger"
                    label={t('loop.ui.action.stop')}
                    busy={busy === 'stop'}
                    disabled={!client || busy !== null}
                    onPress={() => setConfirmStop(true)}
                  />
                ) : null}
                {!readOnly && continues ? (
                  <Button
                    compact
                    tone="primary"
                    label={t(loop.stopReason === 'maxIterations' ? 'loop.ui.action.rerun' : 'loop.ui.action.continue')}
                    busy={busy === 'resume'}
                    disabled={!client || busy !== null || botWorking}
                    onPress={() => runAction('resume')}
                  />
                ) : null}
                {canControl && discards && loop.state !== 'passed' ? (
                  <Button
                    compact
                    tone="danger"
                    label={t('loop.ui.action.discard')}
                    busy={busy === 'discard'}
                    disabled={!client || busy !== null}
                    onPress={() => setConfirmForget('discard')}
                  />
                ) : null}
                {canControl && finished && loop.state !== 'passed' && !discards && !loop.completedAt ? (
                  <Button
                    compact
                    label={t('loop.ui.action.forget')}
                    busy={busy === 'forget'}
                    disabled={!client || busy !== null}
                    onPress={() => setConfirmForget('forget')}
                  />
                ) : null}
                {loop.paneOpen && loop.paneId ? (
                  <Button compact label={t('loop.ui.action.viewInPane')} onPress={openBotPane} />
                ) : null}
              </View>

              {finished ? (
                <LoopFinalReportSection loop={loop} report={report} rounds={rounds} onJumpToTurn={jumpToTurn} />
              ) : null}
            </View>

            {loop.state === 'paused' ? (
              <View style={styles.warnCard}>
                <View style={styles.inlineRow}>
                  <StatusDot tone="wait" />
                  <Text style={styles.warnTitle}>{stopLabel || t('loop.ui.state.paused')}</Text>
                  <View style={styles.spacer} />
                  {loop.paneOpen && loop.paneId ? (
                    <Pressable accessibilityRole="button" onPress={openBotPane}>
                      <Text style={styles.linkText}>{t('loop.ui.progress.openBot')} →</Text>
                    </Pressable>
                  ) : null}
                </View>
                <Text style={styles.warnText}>{t(pauseGuideKey(loop))}</Text>
              </View>
            ) : null}

            {proposing ? proposalsCard : null}

            {whyStopped ? (
              <View style={styles.card} testID="loop-why-stopped">
                <View style={styles.inlineRow}>
                  <StatusDot tone={chip!.tone} />
                  <Text style={styles.checkName}>{t('loop.ui.why.title')}</Text>
                </View>
                {whyStopped.sentences.map((sentence, index) => (
                  <Text key={index} style={styles.goal}>{sanitizeDisplayText(sentence)}</Text>
                ))}
                {whyStopped.fixes.length > 0 ? (
                  <View style={styles.infoBox}>
                    <Text style={styles.sectionLabel}>{t('loop.ui.why.fixTitle')}</Text>
                    {whyStopped.fixes.map((fix) => (
                      <Text key={fix} style={styles.infoText}>{'• '}{fix}</Text>
                    ))}
                  </View>
                ) : null}
              </View>
            ) : null}

            {long ? (
              <View style={styles.warnRowCard}>
                <StatusDot tone="wait" />
                <Text style={styles.warnText}>
                  {t('loop.ui.long.banner', {
                    time: formatMinutes(elapsed, t),
                    set: formatMinutes(loop.limits.maxMinutes, t),
                  })}
                </Text>
              </View>
            ) : null}

            {latestJudgeUnavailable?.reason ? (
              <View style={styles.warnRowCard}>
                <StatusDot tone="wait" />
                <Text style={styles.warnText}>
                  {t('loop.ui.judge.title')} · {t('loop.ui.judge.unavailable')}:{' '}
                  {sanitizeDisplayText(latestJudgeUnavailable.reason)}
                </Text>
              </View>
            ) : null}

            {switchedFromLabel && activeAgentLabel && switchedFromLabel !== activeAgentLabel ? (
              <View style={styles.warnRowCard}>
                <StatusDot tone="wait" />
                <Text style={styles.warnText}>
                  {t('loop.ui.fallback.switchedNote', { from: switchedFromLabel, to: activeAgentLabel })}
                </Text>
              </View>
            ) : null}

            <LoopProgressSection loop={loop} storedAt={storedAt} liveRound={rounds?.live ?? null} onOpenBot={openBotPane} />

            <LoopAgentNotesCard
              loopId={loop.id}
              notes={agentNotes}
              finished={finished}
              canSend={canControl && Boolean(client)}
              disabled={busy !== null}
              onSendNote={handleSendNote}
            />

            {proposing ? null : proposalsCard}

            {finished ? (
              <LoopPointCard
                loop={loop}
                disabled={busy !== null}
                answer={canImprove && client ? (said) => keepAnswer(client.loopPoint(loop.id, said)) : null}
              />
            ) : null}

            <LoopMetricCards loop={loop} report={report} elapsed={elapsed} long={long} />

            <LoopCriteriaCard loop={loop} report={report} checking={checking} />

            {showGuardCard ? (
              <View style={styles.card}>
                <View style={styles.inlineRow}>
                  <StatusDot tone="wait" />
                  <Text style={styles.checkName}>{t('loop.ui.guard.title')}</Text>
                  <View style={styles.spacer} />
                  <View style={[styles.pill, { backgroundColor: palette.waitSoft }]}>
                    <Text style={[styles.pillText, { color: palette.warning }]}>
                      {t('loop.ui.guard.flagCount', { count: Math.max(guardFlags.length, touched.length > 0 ? 1 : 0) })}
                    </Text>
                  </View>
                </View>
                {guardFlags.length > 0 ? (
                  <View style={styles.chipWrap}>
                    {guardFlags.map((flag) => (
                      <View key={flag} style={[styles.pill, { backgroundColor: palette.waitSoft }]}>
                        <Text style={[styles.pillText, { color: palette.warning }]}>{guardFlagWords(flag, t)}</Text>
                      </View>
                    ))}
                  </View>
                ) : null}
                <Text style={styles.meta}>
                  {[
                    t('loop.ui.guard.protectedFiles', { count: loop.guard.protectedFiles }),
                    t('loop.ui.guard.tests', { start: loop.guard.testsAtStart, now: loop.guard.testsNow }),
                    loop.guard.skipsAdded > 0 ? t('loop.ui.guard.skips', { count: loop.guard.skipsAdded }) : undefined,
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                </Text>
                {touched.length > 0 ? (
                  <View style={styles.listGap}>
                    <Text style={styles.sectionLabel}>{t('loop.ui.guard.touched')}</Text>
                    {touched.map((file) => (
                      <Text key={file} style={styles.monoLine}>
                        {sanitizeDisplayText(file)}
                      </Text>
                    ))}
                  </View>
                ) : null}
              </View>
            ) : null}

            <LoopOutcomeSummary
              loop={loop}
              report={report}
              onJumpToTurn={jumpToTurn}
              onOpenFile={canFiles ? openFile : undefined}
            />

            <View
              style={styles.timelineSection}
              onLayout={(event) => {
                timelineY.current = event.nativeEvent.layout.y;
              }}
            >
              <View style={styles.inlineRow}>
                <Text style={styles.timelineTitle}>{t('loop.ui.report.timelineTitle')}</Text>
                {turns.length > 0 ? (
                  <Text style={styles.monoLine}>{t('loop.ui.report.turnsCount', { count: turns.length })}</Text>
                ) : null}
                <View style={styles.spacer} />
                {filteredNewest.length > 1 ? (
                  <Pressable accessibilityRole="button" onPress={toggleAllTurns}>
                    <Text style={styles.linkText}>
                      {t(allShownOpen ? 'loop.ui.report.collapseAll' : 'loop.ui.report.expandAll')}
                    </Text>
                  </Pressable>
                ) : null}
              </View>

              {showFilters && filterOptions.length > 1 ? (
                <SegmentedControl options={filterOptions} value={activeFilter} onChange={setFilter} />
              ) : null}

              {newest.length > 1 ? (
                <ScrollView
                  horizontal
                  showsHorizontalScrollIndicator={false}
                  contentContainerStyle={styles.stripRow}
                  testID="loop-turn-strip"
                >
                  {turns.map((turn) => {
                    const label = turnLabel(turn, loop, t);
                    const open = isTurnOpen(turn.key);
                    const colors = toneColors(palette, label.chip.tone);
                    return (
                      <Pressable
                        key={turn.key}
                        accessibilityRole="button"
                        onPress={() => jumpToTurn(turn.key)}
                        style={({ pressed }) => [
                          styles.stripPill,
                          open && { borderColor: colors.ink, backgroundColor: colors.soft },
                          pressed && styles.pressedSoft,
                        ]}
                      >
                        <StatusDot tone={label.chip.tone} />
                        <Text style={[styles.stripName, open && { color: colors.ink }]}>{label.name}</Text>
                        <Text style={styles.stripSub}>{label.chip.label}</Text>
                      </Pressable>
                    );
                  })}
                </ScrollView>
              ) : null}

              {loose.map((judgement, index) => (
                <JudgementCard key={`${judgement.at}:${index}`} judgement={judgement} />
              ))}

              {roundsError ? (
                <View style={styles.listGap}>
                  <ErrorBanner message={roundsError} />
                  <View style={styles.actions}>
                    <Button compact label={t('phone.files.retry')} onPress={() => fetchRounds(true)} />
                  </View>
                </View>
              ) : null}
              {roundsLoading && !rounds && newest.length > 0 ? (
                <Text style={styles.note}>{t('phone.loops.roundsLoading')}</Text>
              ) : null}

              {newest.length === 0 ? (
                <Text style={styles.note}>{t('loop.ui.timeline.empty')}</Text>
              ) : filteredNewest.length === 0 ? (
                <Text style={styles.note}>{t('loop.ui.report.filterEmpty')}</Text>
              ) : (
                <View
                  style={styles.listGap}
                  testID="loop-turn-list"
                  onLayout={(event) => {
                    turnListY.current = event.nativeEvent.layout.y;
                  }}
                >
                  {filteredNewest.map((turn) => {
                    const isOpen = isTurnOpen(turn.key);
                    return (
                      <View
                        key={turn.key}
                        testID={`loop-turn-item-${turn.key}`}
                        onLayout={(event) => {
                          const y = event.nativeEvent.layout.y;
                          turnOffsets.current[turn.key] = y;
                          if (pendingJump.current === turn.key) {
                            pendingJump.current = null;
                            scrollToTurnOffset(y);
                          }
                        }}
                      >
                        <LoopRoundCard
                          loop={loop}
                          turn={turn}
                          why={isOpen ? whyTurn(loop, turns, turnIndexByKey.get(turn.key) ?? -1, t) : ''}
                          round={roundOf(rounds, turn)}
                          open={isOpen}
                          now={turn.running ? now : 0}
                          onToggle={handleToggleTurn}
                          onReveal={loop.paneOpen ? openBotPane : undefined}
                          onOpenFile={canFiles ? openFile : undefined}
                        />
                      </View>
                    );
                  })}
                </View>
              )}

              {startClock ? (
                <Text style={styles.timelineStart}>
                  {[
                    t('loop.ui.timeline.started', { at: startClock }),
                    loop.baseCommit ? t('loop.ui.detail.baseCommit', { sha: loop.baseCommit.slice(0, 7) }) : undefined,
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                </Text>
              ) : null}
            </View>

            {loop.state === 'passed' && !readOnly ? (
              <LoopFinishBar
                loop={loop}
                report={report}
                baseBranch={baseBranch}
                busy={busy !== null || storedAt !== undefined}
                mergeAction={mergeAction}
                mergeBlocked={botWorking || stepping}
                mergeNote={mergeNote}
                canCheck={canCheck && Boolean(loop.paneOpen)}
                canResolve={offersResolve}
                canDiscard={canControl && discards}
                canCloseLoop={canControl && !loop.completedAt}
                onMerge={mergeAction ? handleMerge : undefined}
                onResolve={offersResolve ? handleResolveConflict : undefined}
                onOpenChecks={canCheck && loop.paneOpen ? openMergeChecks : undefined}
                onViewPane={openBotPane}
                onDiscard={canControl && discards ? requestDiscard : undefined}
                onOpenWorkMap={canWorkMap && loop.workspaceId ? openWorkMap : undefined}
                onOpenFiles={canFiles && loop.workspaceId ? openFilesList : undefined}
                onCloseLoop={canControl && !loop.completedAt ? requestCloseLoop : undefined}
              />
            ) : null}

            <ConfirmDialog
              visible={confirmStop}
              title={t('phone.loops.stopConfirmTitle')}
              description={t('phone.loops.stopConfirmBody', { title: sanitizeDisplayText(loop.title) })}
              confirmLabel={t('loop.ui.action.stop')}
              destructive
              busy={busy === 'stop'}
              onConfirm={() => runAction('stop')}
              onCancel={() => setConfirmStop(false)}
            />

            <ConfirmDialog
              visible={confirmForget !== null}
              title={t(
                confirmForget === 'discard' ? 'phone.loops.discardConfirmTitle' : 'phone.loops.forgetConfirmTitle',
              )}
              description={t(
                confirmForget === 'discard' ? 'phone.loops.discardConfirmBody' : 'phone.loops.forgetConfirmBody',
                { title: sanitizeDisplayText(loop.title) },
              )}
              confirmLabel={t(confirmForget === 'discard' ? 'loop.ui.action.discard' : 'loop.ui.detail.closeLoop')}
              destructive={confirmForget === 'discard'}
              busy={busy === 'forget' || busy === 'discard'}
              onConfirm={() => runForget(confirmForget === 'discard')}
              onCancel={() => setConfirmForget(null)}
            />

            <ConfirmDialog
              visible={warnedMerge !== null}
              title={t('git.checks.merge.title')}
              description={warnedMerge ? mergeConfirmText(warnedMerge.warnings) : ''}
              confirmLabel={t('git.checks.merge.confirm')}
              busy={busy === 'merge'}
              onConfirm={() => {
                const again = warnedMerge;
                setWarnedMerge(null);
                if (again) void runWorktreeAction(again.action, true);
              }}
              onCancel={() => setWarnedMerge(null)}
            />

            {checksOpen && canCheck && loop.paneId ? (
              <MergeChecksSheet
                visible={checksOpen}
                sessionId={loop.paneId}
                client={client}
                onClose={() => setChecksOpen(false)}
              />
            ) : null}
          </>
        )}
        </ScrollView>
      </KeyboardAvoidingView>
    </>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    screen: { backgroundColor: palette.background, flex: 1 },
    content: { gap: spacing.lg, padding: layout.gutter, paddingBottom: spacing.xxl * 2 },
    card: {
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: radius.card,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.md,
      padding: spacing.xl,
    },
    warnCard: {
      backgroundColor: palette.waitSoft,
      borderColor: palette.wait,
      borderRadius: radius.card,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.sm,
      padding: spacing.xl,
    },
    warnRowCard: {
      alignItems: 'center',
      backgroundColor: palette.waitSoft,
      borderColor: palette.wait,
      borderRadius: radius.card,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.md,
      padding: spacing.xl,
    },
    warnTitle: { color: palette.warning, fontSize: 13.5, fontWeight: '700' },
    warnText: { color: palette.warning, flex: 1, fontSize: 13.5, fontWeight: '600', lineHeight: 19 },
    infoBox: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.xs,
      padding: spacing.md,
    },
    infoText: { color: palette.text, fontSize: 13, lineHeight: 18 },
    headRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    title: { color: palette.text, flex: 1, fontSize: 18, fontWeight: '700', lineHeight: 23 },
    headline: { color: palette.text, fontSize: 14, fontWeight: '600', lineHeight: 20 },
    goal: { color: palette.text, fontSize: 13.5, lineHeight: 20 },
    meta: { color: palette.textMuted, fontSize: 12.5, lineHeight: 18 },
    metaText: { color: palette.textFaint, fontSize: 12 },
    metaPill: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.round,
      borderWidth: StyleSheet.hairlineWidth,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.xs,
    },
    metaPillInteractive: {
      backgroundColor: palette.accentMuted,
      borderColor: palette.border,
      borderRadius: radius.round,
      borderWidth: StyleSheet.hairlineWidth,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.xs,
    },
    metaPillText: { color: palette.textMuted, fontSize: 11.5, fontWeight: '600' },
    metaPillLink: { color: palette.accent, fontSize: 11.5, fontWeight: '700' },
    metaPillMono: { ...monoText, color: palette.textMuted, fontSize: 11 },
    reviewRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.sm },
    actions: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.md, marginTop: spacing.xs },
    chipWrap: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    pill: { borderRadius: radius.round, paddingHorizontal: spacing.md, paddingVertical: spacing.xs },
    pillText: { fontSize: 12, fontWeight: '700' },
    sectionLabel: { color: palette.textFaint, fontSize: 11.5, fontWeight: '700', letterSpacing: 0.3 },
    inlineRow: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    spacer: { flex: 1 },
    progressWords: { color: palette.text, fontSize: 13.5, fontWeight: '600' },
    meterTrack: {
      backgroundColor: palette.track,
      borderRadius: radius.round,
      height: 5,
      overflow: 'hidden',
      width: '100%',
    },
    meterFill: { height: '100%' },
    listGap: { gap: spacing.md },
    checkRow: { alignItems: 'flex-start', flexDirection: 'row', gap: spacing.sm },
    checkMark: { fontSize: 13.5, fontWeight: '700', width: 16 },
    checkBody: { flex: 1, gap: spacing.xs },
    checkName: { color: palette.text, fontSize: 13.5, fontWeight: '600' },
    monoLine: { ...monoText, color: palette.textMuted, fontSize: 11.5 },
    note: { color: palette.textMuted, fontSize: 13.5, lineHeight: 19, paddingHorizontal: spacing.xs },
    linkText: { color: palette.accent, fontSize: 12.5, fontWeight: '600' },
    pressedSoft: { opacity: 0.72 },
    timelineSection: { gap: spacing.md },
    timelineTitle: { color: palette.text, fontSize: 15, fontWeight: '700' },
    stripRow: { gap: spacing.sm, paddingVertical: spacing.xs },
    stripPill: {
      alignItems: 'center',
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: radius.round,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.sm,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.sm,
    },
    stripName: { color: palette.text, fontSize: 12.5, fontWeight: '700' },
    stripSub: { color: palette.textFaint, fontSize: 11.5 },
    timelineStart: { color: palette.textFaint, fontSize: 12, paddingHorizontal: spacing.xs },
  });
