import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AppState, RefreshControl, ScrollView, StyleSheet, Text, View } from 'react-native';
import { Stack, router, useLocalSearchParams } from 'expo-router';
import { describeError, isAbortError } from '@/api/client';
import type { CriterionStatus, LoopVerb, MobileLoop, MobileLoopRound, MobileLoopRounds } from '@/api/types';
import { JudgementCard, LoopRoundCard } from '@/components/loops';
import { LoopsPoller } from '@/components/loops-poller';
import { ConfirmDialog } from '@/components/sheets';
import { StatusDot } from '@/components/status-dot';
import { BetaBadge, Button, EmptyState, ErrorBanner } from '@/components/ui';
import { useNow } from '@/hooks/use-now';
import { t } from '@/lib/i18n';
import {
  buildMobileFinalSummary,
  checkProgressStateLabel,
  criterionDetail,
  criterionTitle,
  drivenMinutes,
  failedCriterionLabel,
  formatDurationMs,
  formatElapsed,
  formatMinutes,
  formatUsd,
  guardFlagWords,
  hasGuardFlags,
  improveEndWords,
  isFinished,
  isNewTestAdded,
  isTurning,
  iterationProgress,
  judgeName,
  lensWords,
  loopReview,
  loopStages,
  loopTurns,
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
  whyProgressNow,
  whyTurn,
} from '@/lib/loops';
import { useHostsStore } from '@/store/hosts';
import { useHostClient, useHostState } from '@/store/live';
import { refreshLoops, useLoopsStore } from '@/store/loops';
import { showToast } from '@/store/toast';
import { layout, monoText, radius, spacing, toneColors, usePalette, useStyles, type Palette } from '@/theme';

const REFRESH_MS = 10_000;
const TURN_ROUNDS_MS = 4_000;
const FINAL_STEPS_SHOWN = 6;

const CRITERION_MARKS: Record<CriterionStatus, string> = { passed: '✓', failed: '✗', pending: '◌' };
const CHECK_MARKS: Readonly<Record<string, string>> = { waiting: '◌', running: '▸', passed: '✓', failed: '✗' };

function LoopProgressSection({ loop, liveRound }: { loop: MobileLoop; liveRound: MobileLoopRound | null }) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const progress = loop.progress;
  const now = useNow(1_000, loop.state === 'running' && Boolean(progress));
  const words = progressWords(loop, t);
  if (!progress || !words) return null;
  const elapsed = sinceMs(progress.since, now);
  const stages = loopStages(loop);
  const whyNow = whyProgressNow(loop, t);
  const plan = planDone(liveRound);
  const activeStep =
    liveRound?.plan.find((s) => s.status === 'in_progress') ?? liveRound?.plan.find((s) => s.status === 'pending');

  return (
    <View style={styles.card}>
      <Text style={styles.sectionLabel}>{t('loop.ui.progress.title')}</Text>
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
 * One loop detail screen (MC-158 / MC-231): status & phase, final report for finished loops,
 * live progress & why, guided pause callout, peer agent notes, stats, guard, criteria, and collapsible per-turn records.
 */
export default function LoopDetailScreen() {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const { hostId, loopId } = useLocalSearchParams<{ hostId: string; loopId: string }>();
  const host = useHostsStore((state) => state.hosts.find((entry) => entry.id === hostId));
  const state = useHostState(hostId);
  const client = useHostClient(hostId);
  const entry = useLoopsStore((store) => (hostId ? store.hosts[hostId] : undefined));
  const applyRecord = useLoopsStore((store) => store.applyRecord);
  const loop = entry?.data?.loops.find((item) => item.id === loopId);
  const hostName = state?.hostName || host?.name || '';
  const activeProvider = loop ? state?.sessions.find((s) => s.id === loop.paneId)?.provider : undefined;

  const [busy, setBusy] = useState<LoopVerb | null>(null);
  const [confirmStop, setConfirmStop] = useState(false);
  const [rounds, setRounds] = useState<MobileLoopRounds | null>(null);
  const [roundsLoading, setRoundsLoading] = useState(false);
  const [roundsError, setRoundsError] = useState<string | null>(null);
  const [pulling, setPulling] = useState(false);
  const [openTurns, setOpenTurns] = useState<Record<string, boolean>>({});
  const roundsAbort = useRef<AbortController | null>(null);
  const roundsInFlight = useRef(false);
  const now = useNow(15_000, loop?.state === 'running');

  const key = loop ? roundsKey(loop) : '';
  const liveTurn = loop ? isTurning(loop) : false;
  const finished = loop ? isFinished(loop) : false;

  const fetchRounds = useCallback(
    (force = false) => {
      if (!client || !loopId) return;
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
    [client, loopId],
  );

  useEffect(() => {
    setRounds(null);
    setRoundsError(null);
    setPulling(false);
    setOpenTurns({});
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

  useEffect(() => () => roundsAbort.current?.abort(), []);

  const runAction = (verb: LoopVerb) => {
    if (!client || !hostId || !loop || busy) return;
    setBusy(verb);
    client
      .loopAction(loop.id, verb)
      .then((raw) => {
        const parsed = parseLoop(raw);
        if (parsed) applyRecord(hostId, parsed);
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
        setBusy(null);
        setConfirmStop(false);
        refreshLoops(hostId);
      });
  };

  const { turns, loose } = useMemo(
    () => (loop ? loopTurns(loop) : { turns: [], loose: [] }),
    [loop],
  );
  const turnIndexByKey = useMemo(() => new Map(turns.map((turn, idx) => [turn.key, idx])), [turns]);
  const newest = useMemo(() => [...turns].reverse(), [turns]);
  const newestKey = newest[0]?.key ?? null;
  const runningKeys = useMemo(() => new Set(turns.filter((turn) => turn.running).map((turn) => turn.key)), [turns]);
  const finalSummary = useMemo(
    () => (loop && finished ? buildMobileFinalSummary(loop, turns, rounds) : null),
    [loop, finished, turns, rounds],
  );

  const handleToggleTurn = useCallback(
    (turnKey: string) => {
      setOpenTurns((prev) => ({
        ...prev,
        [turnKey]: !(prev[turnKey] ?? (runningKeys.has(turnKey) || turnKey === newestKey)),
      }));
    },
    [newestKey, runningKeys],
  );

  if (!hostId || !host) {
    return <EmptyState title={t('phone.workspaces.hostNotFound.title')} icon="hosts" />;
  }

  const chip = loop ? rowChip(loop, Boolean(loop.paneOpen), t) : null;
  const chipColors = chip ? toneColors(palette, chip.tone) : null;
  const elapsed = loop ? drivenMinutes(loop, now) : 0;
  const long = loop ? ranLong(loop, now) : false;
  const phaseLabel = loop?.state === 'running' ? phaseWords(loop.phase, t) : '';
  const stopLabel = loop ? pauseReasonWords(loop, t) || stopReasonWords(loop.stopReason, t) : '';
  const iter = loop ? iterationProgress(loop) : { current: 0, max: 1 };
  const guardFlags = loop?.guard?.flags ?? [];
  const touched = loop?.guard?.touched ?? [];
  const showGuardCard = loop ? hasGuardFlags(loop) || touched.length > 0 : false;
  const judgements = loop?.judgements ?? [];
  const latestJudgeUnavailable =
    judgements.length > 0 && judgements[judgements.length - 1]?.verdict === 'unavailable'
      ? judgements[judgements.length - 1]!
      : null;
  const review = loop ? loopReview(loop, Boolean(loop.paneOpen)) : null;
  const switchedFromLabel = loop?.switchedFromProvider ? judgeName(loop.switchedFromProvider) : null;
  const activeAgentLabel = activeProvider ? judgeName(activeProvider) : null;
  const agentNotes = loop?.agentNotes ?? [];
  const newTestAdded = loop ? isNewTestAdded(loop) : false;
  const newTestCount = loop ? Math.max(0, (loop.guard?.testsNow ?? 0) - (loop.guard?.testsAtStart ?? 0)) : 0;

  return (
    <>
      <Stack.Screen options={{ title: loop ? sanitizeDisplayText(loop.title) : t('loop.ui.tab') }} />
      {!loop || !finished ? <LoopsPoller hostId={hostId} everyMs={REFRESH_MS} /> : null}
      <ScrollView
        style={styles.screen}
        contentContainerStyle={styles.content}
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
        ) : !loop ? (
          entry?.data ? (
            <EmptyState title={t('phone.loops.gone')} icon="loops" />
          ) : entry?.error ? (
            <ErrorBanner message={entry.error} />
          ) : (
            <Text style={styles.note}>{t('phone.loops.loading')}</Text>
          )
        ) : (
          <>
            <View style={styles.card}>
              <View style={styles.headRow}>
                <StatusDot tone={chip!.tone} />
                <Text style={styles.title}>{sanitizeDisplayText(loop.title)}</Text>
                <BetaBadge />
              </View>

              <View style={styles.chipWrap}>
                <View style={[styles.pill, { backgroundColor: chipColors!.soft }]}>
                  <Text style={[styles.pillText, { color: chipColors!.ink }]}>
                    {phaseLabel ? `${chip!.label} · ${phaseLabel}` : chip!.label}
                  </Text>
                </View>
                {stopLabel ? (
                  <View style={[styles.pill, { backgroundColor: chipColors!.soft }]}>
                    <Text style={[styles.pillText, { color: chipColors!.ink }]}>{stopLabel}</Text>
                  </View>
                ) : null}
              </View>

              {loop.goal ? <Text style={styles.goal}>{sanitizeDisplayText(loop.goal)}</Text> : null}

              <Text style={styles.meta}>
                {[
                  loop.bot ? t('loop.ui.detail.bot', { bot: sanitizeDisplayText(loop.bot) }) : undefined,
                  loop.workspace ? sanitizeDisplayText(loop.workspace) : undefined,
                  hostName,
                  loop.branch ? t('loop.ui.detail.branch', { branch: sanitizeDisplayText(loop.branch) }) : undefined,
                  loop.baseCommit ? t('loop.ui.detail.baseCommit', { sha: loop.baseCommit.slice(0, 7) }) : undefined,
                ]
                  .filter(Boolean)
                  .join(' · ')}
              </Text>

              {review ? (
                <View style={styles.reviewRow}>
                  {review === 'merged' ? <StatusDot tone="done" /> : null}
                  <Text style={styles.meta}>
                    {review === 'open'
                      ? t('loop.ui.detail.review')
                      : review === 'merged'
                        ? loop.mergedBaseBranch
                          ? `${t('loop.ui.detail.merged', { sha: sanitizeDisplayText((loop.mergedCommit ?? '').slice(0, 8)) })} · ${sanitizeDisplayText(loop.mergedBaseBranch)}`
                          : t('loop.ui.detail.merged', { sha: sanitizeDisplayText((loop.mergedCommit ?? '').slice(0, 8)) })
                        : t('loop.ui.detail.reviewClosed')}
                  </Text>
                </View>
              ) : null}

              {entry?.error ? <ErrorBanner message={entry.error} /> : null}

              <View style={styles.actions}>
                {loop.state === 'running' ? (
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
                {loop.state === 'paused' ? (
                  <Button
                    compact
                    tone="primary"
                    label={t('loop.ui.action.resume')}
                    busy={busy === 'resume'}
                    disabled={!client || busy !== null}
                    onPress={() => runAction('resume')}
                  />
                ) : null}
                {loop.state === 'running' || loop.state === 'paused' ? (
                  <Button
                    compact
                    tone="danger"
                    label={t('loop.ui.action.stop')}
                    busy={busy === 'stop'}
                    disabled={!client || busy !== null}
                    onPress={() => setConfirmStop(true)}
                  />
                ) : null}
                {loop.paneOpen && loop.paneId ? (
                  <Button
                    compact
                    label={t('loop.ui.action.viewInPane')}
                    onPress={() => router.push(`/host/${hostId}/session/${loop.paneId}`)}
                  />
                ) : null}
              </View>
            </View>

            {finalSummary ? (
              <View style={styles.card}>
                <Text style={styles.sectionLabel}>{t('loop.ui.final.title')}</Text>
                <View style={styles.chipWrap}>
                  {finalSummary.criteriaTotal > 0 ? (
                    <View
                      style={[
                        styles.pill,
                        {
                          backgroundColor:
                            finalSummary.criteriaPassed === finalSummary.criteriaTotal ? palette.doneSoft : palette.waitSoft,
                        },
                      ]}
                    >
                      <Text
                        style={[
                          styles.pillText,
                          {
                            color:
                              finalSummary.criteriaPassed === finalSummary.criteriaTotal ? palette.success : palette.warning,
                          },
                        ]}
                      >
                        {t('loop.ui.report.metric.criteriaPassed', {
                          passed: finalSummary.criteriaPassed,
                          total: finalSummary.criteriaTotal,
                        })}
                      </Text>
                    </View>
                  ) : null}
                  {finalSummary.newTestAdded ? (
                    <View style={[styles.pill, { backgroundColor: palette.doneSoft }]}>
                      <Text style={[styles.pillText, { color: palette.success }]}>
                        {t('loop.ui.report.newTestAdded', { count: finalSummary.newTestCount })}
                      </Text>
                    </View>
                  ) : null}
                  {finalSummary.keptImprovements.length > 0 ? (
                    <View style={[styles.pill, { backgroundColor: palette.doneSoft }]}>
                      <Text style={[styles.pillText, { color: palette.success }]}>
                        {t('loop.ui.report.metric.improveKept', {
                          kept: finalSummary.keptImprovements.length,
                          total: finalSummary.totalImprovements,
                        })}
                      </Text>
                    </View>
                  ) : null}
                  {finalSummary.changedFiles > 0 ? (
                    <View style={[styles.pill, { backgroundColor: palette.surfaceRaised }]}>
                      <Text style={[styles.pillText, { color: palette.textMuted }]}>
                        {t('loop.ui.report.metric.filesCount', { count: finalSummary.changedFiles })} (+{finalSummary.added} −
                        {finalSummary.removed})
                      </Text>
                    </View>
                  ) : null}
                </View>

                {finalSummary.steps.length > 0 ? (
                  <View style={styles.listGap}>
                    <Text style={styles.sectionLabel}>{t('loop.ui.final.did')}</Text>
                    {finalSummary.steps.slice(0, FINAL_STEPS_SHOWN).map(({ turn, index, summary }) => {
                      const label = turnLabel(turn, t);
                      return (
                        <View key={turn.key} style={styles.checkRow}>
                          <StatusDot tone={label.chip.tone} />
                          <View style={styles.checkBody}>
                            <Text style={styles.checkName}>{label.name}</Text>
                            <Text numberOfLines={2} style={styles.meta}>
                              {sanitizeDisplayText(summary || whyTurn(loop, turns, index, t))}
                            </Text>
                          </View>
                        </View>
                      );
                    })}
                  </View>
                ) : null}

                <View style={styles.listGap}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.final.changed')}</Text>
                  {finalSummary.conclusion ? (
                    <Text numberOfLines={10} style={styles.goal}>
                      {sanitizeDisplayText(finalSummary.conclusion)}
                    </Text>
                  ) : (
                    <Text style={styles.meta}>
                      {finalSummary.changedFiles > 0
                        ? `${t('loop.ui.report.metric.filesCount', { count: finalSummary.changedFiles })} (+${finalSummary.added} −${finalSummary.removed})`
                        : t('loop.ui.report.metric.noChanges')}
                    </Text>
                  )}
                  {finalSummary.keptImprovements.length > 0 ? (
                    <View style={styles.infoBox}>
                      <Text style={styles.sectionLabel}>{t('loop.ui.final.improvementsSummary')}</Text>
                      {finalSummary.keptImprovements.map((imp) => (
                        <Text key={imp.key} style={styles.meta}>
                          • {lensWords(imp.lens, t)}
                          {imp.summary ? `: ${sanitizeDisplayText(imp.summary)}` : ''}
                        </Text>
                      ))}
                    </View>
                  ) : null}
                </View>
              </View>
            ) : null}

            {loop.state === 'paused' ? (
              <View style={styles.warnCard}>
                <StatusDot tone="wait" />
                <Text style={styles.warnText}>{t(pauseGuideKey(loop))}</Text>
              </View>
            ) : null}

            {long ? (
              <View style={styles.warnCard}>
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
              <View style={styles.warnCard}>
                <StatusDot tone="wait" />
                <Text style={styles.warnText}>
                  {t('loop.ui.judge.title')} · {t('loop.ui.judge.unavailable')}:{' '}
                  {sanitizeDisplayText(latestJudgeUnavailable.reason)}
                </Text>
              </View>
            ) : null}

            {switchedFromLabel && activeAgentLabel && switchedFromLabel !== activeAgentLabel ? (
              <View style={styles.warnCard}>
                <StatusDot tone="wait" />
                <Text style={styles.warnText}>
                  {t('loop.ui.fallback.switchedNote', { from: switchedFromLabel, to: activeAgentLabel })}
                </Text>
              </View>
            ) : null}

            <View style={styles.card}>
              <View style={styles.statsGrid}>
                <View style={styles.statCell}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.stat.iterations')}</Text>
                  <Text style={styles.statValue}>
                    {iter.current} / {iter.max}
                  </Text>
                </View>
                <View style={styles.statCell}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.stat.cost')}</Text>
                  <Text style={styles.statValue}>{formatUsd(loop.costUsd)}</Text>
                </View>
                <View style={styles.statCell}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.stat.elapsed')}</Text>
                  <Text style={[styles.statValue, long && { color: palette.warning }]}>
                    {formatMinutes(elapsed, t)}
                  </Text>
                </View>
                <View style={styles.statCell}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.stat.guard')}</Text>
                  <Text
                    style={[
                      styles.statValue,
                      {
                        color:
                          loop.guard?.unavailable || guardFlags.length > 0 ? palette.warning : palette.success,
                      },
                    ]}
                  >
                    {loop.guard?.unavailable
                      ? t(
                          loop.guard.unavailableReason === 'noGit'
                            ? 'loop.ui.guard.unavailableNoGit'
                            : 'loop.ui.guard.unavailable',
                        )
                      : guardFlags.length === 0
                        ? t('loop.ui.guard.clean')
                        : t('loop.ui.guard.flagCount', { count: guardFlags.length })}
                  </Text>
                </View>
              </View>
            </View>

            <LoopProgressSection loop={loop} liveRound={rounds?.live ?? null} />

            {agentNotes.length > 0 ? (
              <View style={styles.card}>
                <Text style={styles.sectionLabel}>{t('loop.ui.notes.title')}</Text>
                <View style={styles.listGap}>
                  {agentNotes.map((note) => (
                    <View key={note.id} style={styles.infoBox}>
                      <View style={styles.inlineRow}>
                        <Text style={styles.checkName}>{sanitizeDisplayText(note.from)}</Text>
                        <View
                          style={[
                            styles.pill,
                            { backgroundColor: note.delivered ? palette.doneSoft : palette.runSoft },
                          ]}
                        >
                          <Text
                            style={[
                              styles.pillText,
                              { color: note.delivered ? palette.success : palette.accent },
                            ]}
                          >
                            {t(note.delivered ? 'loop.ui.notes.delivered' : 'loop.ui.notes.pending')}
                          </Text>
                        </View>
                      </View>
                      <Text style={styles.infoText}>{sanitizeDisplayText(note.text)}</Text>
                    </View>
                  ))}
                </View>
              </View>
            ) : null}

            <View style={styles.card}>
              <Text style={styles.sectionLabel}>{t('loop.ui.criteria.label')}</Text>
              <View style={styles.listGap}>
                {loop.criteria.map((c) => {
                  const markColor =
                    c.status === 'passed'
                      ? palette.success
                      : c.status === 'failed'
                        ? palette.danger
                        : palette.textMuted;
                  const detail = criterionDetail(c, t);
                  const dur = formatDurationMs(c.evidence?.durationMs);
                  return (
                    <View key={c.id} style={styles.checkRow}>
                      <Text style={[styles.checkMark, { color: markColor }]}>{CRITERION_MARKS[c.status] ?? '◌'}</Text>
                      <View style={styles.checkBody}>
                        <View style={styles.inlineRow}>
                          <Text style={styles.checkName}>{criterionTitle(c)}</Text>
                          <View style={styles.spacer} />
                          {dur ? <Text style={styles.metaText}>{dur}</Text> : null}
                        </View>
                        {detail ? (
                          <Text numberOfLines={2} style={styles.monoLine}>
                            {sanitizeDisplayText(detail)}
                          </Text>
                        ) : null}
                        {c.evidence?.summary ? (
                          <Text style={styles.metaText}>{sanitizeDisplayText(c.evidence.summary)}</Text>
                        ) : null}
                      </View>
                    </View>
                  );
                })}
                {loop.requireNewTest ? (
                  <View style={styles.checkBody}>
                    <View
                      style={[
                        styles.pill,
                        {
                          backgroundColor: newTestAdded ? palette.doneSoft : palette.waitSoft,
                          alignSelf: 'flex-start',
                        },
                      ]}
                    >
                      <Text style={[styles.pillText, { color: newTestAdded ? palette.success : palette.warning }]}>
                        {newTestAdded
                          ? `✓ ${t('loop.ui.report.newTestAdded', { count: newTestCount })}`
                          : `＋ ${t('loop.ui.criteria.needsNewTest')}`}
                      </Text>
                    </View>
                    <Text style={styles.metaText}>{t('loop.ui.criteria.needsNewTestHelp')}</Text>
                  </View>
                ) : null}
              </View>
            </View>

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

            {loop.judge && judgements.length === 0 ? (
              <Text style={styles.note}>
                {t('loop.ui.judge.title')} · {t('loop.ui.judge.waiting')}
              </Text>
            ) : null}
            {loop.improveEnd ? (
              <Text style={styles.note}>
                {t('loop.ui.improve.title')} · {improveEndWords(loop.improveEnd, t)}
              </Text>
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
            ) : (
              <View style={styles.listGap}>
                {newest.map((turn) => {
                  const isOpen = openTurns[turn.key] ?? (turn.running || turn === newest[0]);
                  return (
                    <LoopRoundCard
                      key={turn.key}
                      loop={loop}
                      turn={turn}
                      why={isOpen ? whyTurn(loop, turns, turnIndexByKey.get(turn.key) ?? -1, t) : ''}
                      round={roundOf(rounds, turn)}
                      open={isOpen}
                      now={turn.running ? now : 0}
                      onToggle={handleToggleTurn}
                    />
                  );
                })}
              </View>
            )}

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
          </>
        )}
      </ScrollView>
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
      alignItems: 'center',
      backgroundColor: palette.waitSoft,
      borderColor: palette.wait,
      borderRadius: radius.card,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.md,
      padding: spacing.xl,
    },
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
    goal: { color: palette.text, fontSize: 14, lineHeight: 20 },
    meta: { color: palette.textMuted, fontSize: 12.5, lineHeight: 18 },
    metaText: { color: palette.textFaint, fontSize: 12 },
    reviewRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.sm },
    actions: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.md, marginTop: spacing.xs },
    chipWrap: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    pill: { borderRadius: radius.round, paddingHorizontal: spacing.md, paddingVertical: spacing.xs },
    pillText: { fontSize: 12, fontWeight: '700' },
    statsGrid: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.lg },
    statCell: { gap: spacing.xs, minWidth: 120 },
    statValue: { color: palette.text, fontSize: 15, fontWeight: '700' },
    sectionLabel: { color: palette.textFaint, fontSize: 11.5, fontWeight: '700', letterSpacing: 0.3 },
    inlineRow: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    spacer: { flex: 1 },
    progressWords: { color: palette.text, fontSize: 13.5, fontWeight: '600' },
    listGap: { gap: spacing.md },
    checkRow: { alignItems: 'flex-start', flexDirection: 'row', gap: spacing.sm },
    checkMark: { fontSize: 13.5, fontWeight: '700', width: 16 },
    checkBody: { flex: 1, gap: spacing.xs },
    checkName: { color: palette.text, fontSize: 13.5, fontWeight: '600' },
    monoLine: { ...monoText, color: palette.textMuted, fontSize: 11.5 },
    note: { color: palette.textMuted, fontSize: 13.5, lineHeight: 19, paddingHorizontal: spacing.xs },
  });
