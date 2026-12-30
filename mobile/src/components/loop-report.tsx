// Executive summary, KPI scorecard, verification matrix, consolidated outcome blocks,
// interactive peer agent notes, final report, and post-pass finish bar for the mobile loop screen.
import { memo, useEffect, useMemo, useRef, useState } from 'react';
import { Pressable, StyleSheet, Text, TextInput, View } from 'react-native';
import { describeError } from '@/api/client';
import type { MobileLoop, MobileLoopAgentNote, MobileLoopCriterion, MobileLoopRounds } from '@/api/types';
import { AssistantMarkdown } from '@/components/assistant-markdown';
import { Icon } from '@/components/icons';
import { StatusDot } from '@/components/status-dot';
import { Button, ErrorBanner } from '@/components/ui';
import { t } from '@/lib/i18n';
import {
  diffShare,
  formatSignedDelta,
  reportSteps,
  splitFilePath,
  type AggregatedFile,
  type MobileLoopConclusion,
  type MobileLoopReport,
} from '@/lib/loop-report';
import {
  MAXIMUM_AGENT_NOTE_CHARS,
  criterionDetail,
  criterionTitle,
  finishStepStates,
  formatDurationMs,
  formatMinutes,
  formatUsd,
  improveEndWords,
  improvementChip,
  improvementKey,
  improvementName,
  isFinished,
  iterationProgress,
  judgeName,
  meterFraction,
  sanitizeDisplayText,
  turnLabel,
  verdictChip,
} from '@/lib/loops';
import { monoText, radius, spacing, toneColors, usePalette, useStyles, type Palette } from '@/theme';

const CRITERION_MARKS: Record<string, string> = { passed: '✓', failed: '✗', pending: '◌' };
const CRITERION_RANK: Record<string, number> = { failed: 0, pending: 1, passed: 2 };
const FINAL_STEPS_SHOWN = 6;
const AGGREGATED_FILES_LIMIT = 12;
const FILES_SEARCH_THRESHOLD = 10;
const NOTE_COUNTER_THRESHOLD = 400;

export function clockOf(iso: string | null | undefined): string {
  if (!iso) return '';
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return '';
  const hh = String(at.getHours()).padStart(2, '0');
  const mm = String(at.getMinutes()).padStart(2, '0');
  return `${hh}:${mm}`;
}

/** Proportional green/red +/- diff bar shared by KPI cards, aggregated files, and round cards. */
export function DiffBar({ added, removed }: { added: number; removed: number }) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const { addPct, delPct } = diffShare(added, removed);
  if (addPct === 0 && delPct === 0) return null;
  return (
    <View style={styles.diffBar}>
      {addPct > 0 ? <View style={[styles.diffBarPart, { backgroundColor: palette.done, width: `${addPct}%` }]} /> : null}
      {delPct > 0 ? <View style={[styles.diffBarPart, { backgroundColor: palette.err, width: `${delPct}%` }]} /> : null}
    </View>
  );
}

/** What a finished loop did (tappable kept steps) and what changed (outcome strip + Markdown conclusion). */
export const LoopFinalReportSection = memo(function LoopFinalReportSection({
  loop,
  report,
  rounds,
  onJumpToTurn,
}: {
  loop: MobileLoop;
  report: MobileLoopReport;
  rounds: MobileLoopRounds | null;
  onJumpToTurn: (turnKey: string) => void;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const [allSteps, setAllSteps] = useState(false);
  const [wholeResult, setWholeResult] = useState(false);

  useEffect(() => {
    setAllSteps(false);
    setWholeResult(false);
  }, [loop.id]);

  const steps = useMemo(() => reportSteps(report.turns, rounds), [report.turns, rounds]);
  const shown = allSteps ? steps : steps.slice(0, FINAL_STEPS_SHOWN);
  const { conclusion, changes, criteria, improvements, latestJudgement } = report;
  const longResult = conclusion !== null && (conclusion.answer.length > 1400 || conclusion.answer.split('\n').length > 22);
  const judgeChip = latestJudgement ? verdictChip(latestJudgement.judgement, t) : null;
  const criteriaTone = criteria.failed > 0 ? 'err' : criteria.total > 0 && criteria.passed === criteria.total ? 'done' : 'stop';
  const criteriaColors = toneColors(palette, criteriaTone);
  const judgeColors = judgeChip ? toneColors(palette, judgeChip.tone) : null;

  return (
    <View style={styles.finalWrap}>
      {steps.length > 0 ? (
        <View style={styles.finalPart}>
          <Text style={styles.sectionLabel}>{t('loop.ui.final.did')}</Text>
          <View style={styles.listGap}>
            {shown.map(({ turn, index, summary }) => {
              const label = turnLabel(turn, loop, t);
              const chipColors = toneColors(palette, label.chip.tone);
              return (
                <Pressable
                  key={turn.key}
                  accessibilityRole="button"
                  onPress={() => onJumpToTurn(turn.key)}
                  style={({ pressed }) => [styles.stepButton, pressed && styles.pressedSoft]}
                >
                  <StatusDot tone={label.chip.tone} />
                  <View style={styles.stepButtonBody}>
                    <View style={styles.inlineRow}>
                      <Text style={styles.stepButtonName}>{label.name}</Text>
                      <View style={[styles.pill, { backgroundColor: chipColors.soft }]}>
                        <Text style={[styles.pillText, { color: chipColors.ink }]}>{label.chip.label}</Text>
                      </View>
                    </View>
                    {summary ? (
                      <Text numberOfLines={2} style={styles.meta}>
                        {sanitizeDisplayText(summary)}
                      </Text>
                    ) : (
                      <Text numberOfLines={1} style={styles.metaText}>
                        #{index + 1}
                      </Text>
                    )}
                  </View>
                </Pressable>
              );
            })}
          </View>
          {steps.length > FINAL_STEPS_SHOWN ? (
            <Pressable accessibilityRole="button" onPress={() => setAllSteps((open) => !open)}>
              <Text style={styles.linkText}>
                {allSteps
                  ? t('loop.ui.round.fewer')
                  : t('loop.ui.final.moreSteps', { count: steps.length - FINAL_STEPS_SHOWN })}
              </Text>
            </Pressable>
          ) : null}
        </View>
      ) : null}

      <View style={styles.finalPart}>
        <Text style={styles.sectionLabel}>{t('loop.ui.final.changed')}</Text>
        <View style={styles.chipWrap}>
          {criteria.total > 0 ? (
            <View style={[styles.pill, { backgroundColor: criteriaColors.soft }]}>
              <Text style={[styles.pillText, { color: criteriaColors.ink }]}>
                {t('loop.ui.report.metric.criteriaPassed', { passed: criteria.passed, total: criteria.total })}
              </Text>
            </View>
          ) : null}
          {criteria.newTestAdded ? (
            <View style={[styles.pill, { backgroundColor: palette.doneSoft }]}>
              <Text style={[styles.pillText, { color: palette.success }]}>
                {t('loop.ui.report.newTestAdded', { count: criteria.newTestCount })}
              </Text>
            </View>
          ) : null}
          {judgeChip && judgeColors ? (
            <View style={[styles.pill, { backgroundColor: judgeColors.soft }]}>
              <Text style={[styles.pillText, { color: judgeColors.ink }]}>
                {t('loop.ui.judge.title')} · {judgeChip.label}
              </Text>
            </View>
          ) : null}
          {improvements.kept > 0 ? (
            <View style={[styles.pill, { backgroundColor: palette.doneSoft }]}>
              <Text style={[styles.pillText, { color: palette.success }]}>
                {t('loop.ui.report.metric.improveKept', { kept: improvements.kept, total: improvements.total })}
              </Text>
            </View>
          ) : null}
          {changes.files > 0 ? (
            <View style={[styles.pill, { backgroundColor: palette.surfaceRaised }]}>
              <Text style={[styles.pillText, { color: palette.textMuted }]}>
                {t('loop.ui.report.metric.filesCount', { count: changes.files })} (+{changes.added} −{changes.removed})
              </Text>
            </View>
          ) : null}
          {loop.mergedCommit ? (
            <View style={[styles.pill, { backgroundColor: palette.doneSoft }]}>
              <Text style={[styles.pillText, { color: palette.success }]}>
                {t('loop.ui.state.merged')}
                {loop.mergedBaseBranch ? ` · ${sanitizeDisplayText(loop.mergedBaseBranch)}` : ''}
                {' · '}
                {sanitizeDisplayText(loop.mergedCommit.slice(0, 8))}
              </Text>
            </View>
          ) : null}
        </View>

        {conclusion ? (
          <View style={styles.listGap}>
            <View style={longResult && !wholeResult ? styles.markdownCut : undefined}>
              <AssistantMarkdown text={sanitizeDisplayText(conclusion.answer)} compact selectable />
            </View>
            {longResult ? (
              <Pressable accessibilityRole="button" onPress={() => setWholeResult((open) => !open)}>
                <Text style={styles.linkText}>
                  {t(wholeResult ? 'loop.ui.round.fewer' : 'loop.ui.round.wholeAnswer')}
                </Text>
              </Pressable>
            ) : null}
          </View>
        ) : (
          <Text style={styles.meta}>
            {changes.files > 0
              ? `${t('loop.ui.report.metric.filesCount', { count: changes.files })} (+${changes.added} −${changes.removed})`
              : t('loop.ui.report.metric.noChanges')}
          </Text>
        )}

        {improvements.keptNotes.length > 0 ? (
          <View style={styles.infoBox}>
            <Text style={styles.sectionLabel}>{t('loop.ui.final.improvementsSummary')}</Text>
            {improvements.keptNotes.map((note) => (
              <Pressable
                key={note.turn.key}
                accessibilityRole="button"
                onPress={() => onJumpToTurn(note.turn.key)}
                style={({ pressed }) => [pressed && styles.pressedSoft]}
              >
                <Text style={styles.meta}>
                  • <Text style={styles.linkInline}>{improvementName(loop, note, t)}</Text>: {sanitizeDisplayText(note.summary)}
                </Text>
              </Pressable>
            ))}
          </View>
        ) : null}
      </View>
    </View>
  );
});

/** 5-tile responsive KPI scorecard: criteria pass rate, net code changes, iterations, time & cost, guard & tests delta. */
export const LoopMetricCards = memo(function LoopMetricCards({
  loop,
  report,
  elapsed,
  long,
}: {
  loop: MobileLoop;
  report: MobileLoopReport;
  elapsed: number;
  long: boolean;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const { current, max } = iterationProgress(loop);
  const iterPct = Math.round(meterFraction(current, max) * 100);
  const { criteria, changes, guard, improvements } = report;
  const criteriaTone = criteria.failed > 0 ? 'err' : criteria.total > 0 && criteria.passed === criteria.total ? 'done' : 'run';
  const criteriaInk = toneColors(palette, criteriaTone).ink;
  const passPct = criteria.total > 0 ? Math.round((criteria.passed / criteria.total) * 100) : 0;
  const failPct = criteria.total > 0 ? Math.min(100 - passPct, Math.round((criteria.failed / criteria.total) * 100)) : 0;

  return (
    <View style={styles.metricsGrid} testID="loop-metric-cards">
      <View style={styles.metricTile}>
        <Text style={styles.sectionLabel}>{t('loop.ui.report.metric.criteria')}</Text>
        <Text style={[styles.metricFigure, { color: criteriaInk }]}>
          {criteria.passed} / {criteria.total}
        </Text>
        <View style={styles.meterTrack}>
          {passPct > 0 ? <View style={[styles.meterFill, { backgroundColor: palette.done, width: `${passPct}%` }]} /> : null}
          {failPct > 0 ? <View style={[styles.meterFill, { backgroundColor: palette.err, width: `${failPct}%` }]} /> : null}
        </View>
        <Text numberOfLines={1} style={styles.metricSub}>
          {criteria.failed > 0
            ? t('loop.ui.report.metric.criteriaFailed', { count: criteria.failed })
            : criteria.newTestAdded
              ? t('loop.ui.report.newTestAdded', { count: criteria.newTestCount })
              : t('loop.ui.report.metric.criteriaPassed', { passed: criteria.passed, total: criteria.total })}
        </Text>
      </View>

      <View style={styles.metricTile}>
        <Text style={styles.sectionLabel}>{t('loop.ui.report.metric.changes')}</Text>
        <Text numberOfLines={1} style={styles.metricFigure}>
          {changes.files > 0
            ? t('loop.ui.report.metric.filesCount', { count: changes.files })
            : t('loop.ui.report.metric.noChanges')}
        </Text>
        {changes.files > 0 ? <DiffBar added={changes.added} removed={changes.removed} /> : null}
        <Text style={styles.monoLine}>
          {changes.files > 0 || changes.added > 0 || changes.removed > 0 ? (
            <>
              <Text style={{ color: palette.success }}>+{changes.added}</Text>{' '}
              <Text style={{ color: palette.danger }}>−{changes.removed}</Text>
            </>
          ) : (
            '—'
          )}
        </Text>
      </View>

      <View style={styles.metricTile}>
        <Text style={styles.sectionLabel}>{t('loop.ui.stat.iterations')}</Text>
        <Text style={styles.metricFigure}>
          {current} / {max}
        </Text>
        <View style={styles.meterTrack}>
          <View
            style={[
              styles.meterFill,
              {
                backgroundColor:
                  loop.state === 'passed' ? palette.done : loop.state === 'failed' ? palette.err : palette.accent,
                width: `${iterPct}%`,
              },
            ]}
          />
        </View>
        <Text numberOfLines={1} style={styles.metricSub}>
          {improvements.total > 0
            ? t('loop.ui.report.metric.improveKept', { kept: improvements.kept, total: improvements.total })
            : t('loop.ui.report.turnsCount', { count: report.turns.length })}
        </Text>
      </View>

      <View style={styles.metricTile}>
        <Text style={styles.sectionLabel}>{t('loop.ui.stat.elapsed')}</Text>
        <Text style={[styles.metricFigure, long && { color: palette.warning }]}>{formatMinutes(elapsed, t)}</Text>
        <Text numberOfLines={1} style={styles.monoLine}>
          {t('loop.ui.stat.cost')} · {formatUsd(loop.costUsd)}
        </Text>
      </View>

      <View style={[styles.metricTile, styles.metricTileWide]}>
        <Text style={styles.sectionLabel}>{t('loop.ui.stat.guard')}</Text>
        <Text
          style={[
            styles.metricFigure,
            { color: !guard.available || guard.flagCount > 0 ? palette.warning : palette.success },
          ]}
        >
          {!guard.available
            ? t(guard.unavailableReason === 'noGit' ? 'loop.ui.guard.unavailableNoGit' : 'loop.ui.guard.unavailable')
            : guard.flagCount === 0
              ? t('loop.ui.guard.clean')
              : t('loop.ui.guard.flagCount', { count: guard.flagCount })}
        </Text>
        {guard.hasTestCounts || guard.available ? (
          <Text numberOfLines={1} style={styles.metricSub}>
            {guard.hasTestCounts
              ? t('loop.ui.report.metric.testsDelta', {
                  start: guard.testsAtStart,
                  now: guard.testsNow,
                  delta: formatSignedDelta(guard.testsDelta),
                })
              : t('loop.ui.guard.protectedFiles', { count: guard.protectedFiles })}
          </Text>
        ) : null}
      </View>
    </View>
  );
});

/** Verification criteria scorecard: sorted failed -> pending -> passed, with split meter, baseline & flaky tags. */
export const LoopCriteriaCard = memo(function LoopCriteriaCard({
  loop,
  report,
  checking,
}: {
  loop: MobileLoop;
  report: MobileLoopReport;
  checking: boolean;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const baselinePassed = useMemo(() => new Set(loop.baseline?.passed ?? []), [loop.baseline?.passed]);
  const ordered = useMemo(
    () =>
      [...loop.criteria].sort((a: MobileLoopCriterion, b: MobileLoopCriterion) => {
        return (CRITERION_RANK[a.status] ?? 1) - (CRITERION_RANK[b.status] ?? 1);
      }),
    [loop.criteria],
  );
  if (checking && !loop.requireNewTest) return null;
  if (loop.criteria.length === 0 && !loop.requireNewTest) return null;

  const { criteria, flakyCriteriaIds } = report;
  const passPct = criteria.total > 0 ? Math.round((criteria.passed / criteria.total) * 100) : 0;
  const failPct = criteria.total > 0 ? Math.min(100 - passPct, Math.round((criteria.failed / criteria.total) * 100)) : 0;
  const chipTone = criteria.failed > 0 ? 'err' : criteria.total > 0 && criteria.passed === criteria.total ? 'done' : 'run';
  const chipColors = toneColors(palette, chipTone);

  return (
    <View style={styles.card} testID="loop-criteria-card">
      <View style={styles.inlineRow}>
        <Text style={styles.cardTitle}>{t('loop.ui.report.criteriaTitle')}</Text>
        <View style={styles.spacer} />
        {!checking && criteria.total > 0 ? (
          <View style={[styles.pill, { backgroundColor: chipColors.soft }]}>
            <Text style={[styles.pillText, { color: chipColors.ink }]}>
              {t('loop.ui.report.metric.criteriaPassed', { passed: criteria.passed, total: criteria.total })}
            </Text>
          </View>
        ) : null}
      </View>

      {!checking && criteria.total > 0 ? (
        <View style={styles.meterTrack}>
          {passPct > 0 ? <View style={[styles.meterFill, { backgroundColor: palette.done, width: `${passPct}%` }]} /> : null}
          {failPct > 0 ? <View style={[styles.meterFill, { backgroundColor: palette.err, width: `${failPct}%` }]} /> : null}
        </View>
      ) : null}

      <View style={styles.listGap}>
        {!checking
          ? ordered.map((c) => {
              const markColor =
                c.status === 'passed' ? palette.success : c.status === 'failed' ? palette.danger : palette.textMuted;
              const detail = criterionDetail(c, t);
              const dur = formatDurationMs(c.evidence?.durationMs);
              const passedAtStart = baselinePassed.has(c.id);
              const isFlaky = flakyCriteriaIds.has(c.id);
              return (
                <View key={c.id} style={styles.checkRow}>
                  <Text style={[styles.checkMark, { color: markColor }]}>{CRITERION_MARKS[c.status] ?? '◌'}</Text>
                  <View style={styles.checkBody}>
                    <View style={styles.inlineRow}>
                      <Text style={styles.checkName}>{criterionTitle(c)}</Text>
                      <View style={styles.spacer} />
                      {dur ? <Text style={styles.monoMeta}>{dur}</Text> : null}
                    </View>
                    {passedAtStart || isFlaky ? (
                      <View style={styles.chipWrap}>
                        {passedAtStart ? (
                          <View style={styles.tag}>
                            <Text style={styles.tagText}>{t('loop.ui.criteria.passedAtStart')}</Text>
                          </View>
                        ) : null}
                        {isFlaky ? (
                          <View style={[styles.pill, { backgroundColor: palette.waitSoft }]}>
                            <Text style={[styles.pillText, { color: palette.warning }]}>
                              {t('loop.ui.iteration.flaky', { count: 1 })}
                            </Text>
                          </View>
                        ) : null}
                      </View>
                    ) : null}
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
            })
          : null}

        {loop.requireNewTest ? (
          <View style={styles.checkBody}>
            <View
              style={[
                styles.pill,
                {
                  backgroundColor: criteria.newTestAdded ? palette.doneSoft : palette.waitSoft,
                  alignSelf: 'flex-start',
                },
              ]}
            >
              <Text style={[styles.pillText, { color: criteria.newTestAdded ? palette.success : palette.warning }]}>
                {criteria.newTestAdded
                  ? `✓ ${t('loop.ui.report.newTestAdded', { count: criteria.newTestCount })}`
                  : `＋ ${t('loop.ui.criteria.needsNewTest')}`}
              </Text>
            </View>
            <Text style={styles.metaText}>{t('loop.ui.criteria.needsNewTestHelp')}</Text>
          </View>
        ) : null}
      </View>
    </View>
  );
});

/** Isolated memoized peer agent notes card with non-interrupting message input so typing never re-renders LoopDetailScreen. */
export const LoopAgentNotesCard = memo(function LoopAgentNotesCard({
  loopId,
  notes,
  finished,
  canSend,
  disabled,
  onSendNote,
}: {
  loopId: string;
  notes: readonly MobileLoopAgentNote[];
  finished: boolean;
  canSend: boolean;
  disabled: boolean;
  onSendNote: (text: string) => Promise<void>;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const mounted = useRef(true);
  const activeLoopId = useRef(loopId);

  useEffect(() => {
    activeLoopId.current = loopId;
    setDraft('');
    setSending(false);
    setError(null);
  }, [loopId]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const showComposer = !finished && canSend;
  if (notes.length === 0 && !showComposer) return null;

  const submit = async () => {
    const trimmed = draft.trim();
    if (!trimmed || sending || disabled) return;
    const targetId = loopId;
    setSending(true);
    setError(null);
    try {
      await onSendNote(trimmed);
      if (mounted.current && activeLoopId.current === targetId) setDraft('');
    } catch (caught: unknown) {
      if (mounted.current && activeLoopId.current === targetId) {
        setError(describeError(caught));
      }
    } finally {
      if (mounted.current && activeLoopId.current === targetId) setSending(false);
    }
  };

  return (
    <View style={styles.card} testID="loop-agent-notes">
      <View style={styles.inlineRow}>
        <Text style={styles.cardTitle}>{t('loop.ui.notes.title')}</Text>
        {notes.length > 0 ? <Text style={styles.monoMeta}>{notes.length}</Text> : null}
      </View>
      {!finished ? <Text style={styles.metaText}>{t('loop.ui.notes.hint')}</Text> : null}

      {notes.length > 0 ? (
        <View style={styles.listGap}>
          {notes.map((note) => (
            <View key={note.id} style={styles.infoBox}>
              <View style={styles.inlineRow}>
                <Text style={styles.checkName}>{sanitizeDisplayText(note.from)}</Text>
                <View style={[styles.pill, { backgroundColor: note.delivered ? palette.doneSoft : palette.runSoft }]}>
                  <Text style={[styles.pillText, { color: note.delivered ? palette.success : palette.accent }]}>
                    {t(note.delivered ? 'loop.ui.notes.delivered' : 'loop.ui.notes.pending')}
                  </Text>
                </View>
                <View style={styles.spacer} />
                {note.at ? (
                  <Text style={styles.metaText}>{clockOf(note.at) || sanitizeDisplayText(note.at)}</Text>
                ) : null}
              </View>
              <Text style={styles.infoText}>{sanitizeDisplayText(note.text)}</Text>
            </View>
          ))}
        </View>
      ) : null}

      {error ? <ErrorBanner message={error} /> : null}

      {showComposer ? (
        <View style={styles.listGap}>
          <View style={styles.noteForm}>
            <TextInput
              testID="loop-note-input"
              style={styles.noteInput}
              value={draft}
              onChangeText={(next) => {
                setError(null);
                setDraft(next);
              }}
              placeholder={t('loop.ui.notes.placeholder')}
              placeholderTextColor={palette.textFaint}
              accessibilityLabel={t('loop.ui.notes.placeholder')}
              maxLength={MAXIMUM_AGENT_NOTE_CHARS}
              multiline
              textAlignVertical="top"
              editable={!sending && !disabled}
              returnKeyType="send"
              onSubmitEditing={() => void submit()}
            />
            <Button
              compact
              tone="primary"
              label={t('loop.ui.notes.send')}
              busy={sending}
              disabled={disabled || sending || draft.trim().length === 0}
              onPress={() => void submit()}
            />
          </View>
          {draft.length >= NOTE_COUNTER_THRESHOLD ? (
            <Text
              testID="loop-note-counter"
              style={[
                styles.noteCounter,
                draft.length >= MAXIMUM_AGENT_NOTE_CHARS && { color: palette.warning },
              ]}
            >
              {draft.length} / {MAXIMUM_AGENT_NOTE_CHARS}
            </Text>
          ) : null}
        </View>
      ) : null}
    </View>
  );
});

/** Consolidated outcome summary: live conclusion (while running), latest judge verdict, lens ledger, and deduplicated files. */
export const LoopOutcomeSummary = memo(function LoopOutcomeSummary({
  loop,
  report,
  onJumpToTurn,
  onOpenFile,
}: {
  loop: MobileLoop;
  report: MobileLoopReport;
  onJumpToTurn: (turnKey: string) => void;
  onOpenFile?: (filePath: string, runId?: string | null) => void;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const [judgeExpanded, setJudgeExpanded] = useState(false);

  useEffect(() => {
    setJudgeExpanded(false);
  }, [loop.id, report.latestJudgement?.judgement.at]);

  const judgeWaiting = Boolean(loop.judge && !report.latestJudgement);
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
    <View style={styles.listGap} testID="loop-outcome-summary">
      {conclusion ? <ConclusionCard loop={loop} conclusion={conclusion} onJumpToTurn={onJumpToTurn} /> : null}

      {report.latestJudgement || judgeWaiting ? (
        <View style={styles.card} testID="loop-report-judge">
          <View style={styles.inlineRow}>
            <Text style={styles.cardTitle}>{t('loop.ui.judge.title')}</Text>
            <View style={styles.spacer} />
            {report.latestJudgement && report.latestJudgement.totalCount > 1 ? (
              <Text style={styles.metaText}>
                {t('loop.ui.report.judgeCount', { count: report.latestJudgement.totalCount })}
              </Text>
            ) : null}
          </View>
          {report.latestJudgement ? (() => {
            const j = report.latestJudgement.judgement;
            const verdict = verdictChip(j, t);
            const colors = toneColors(palette, verdict.tone);
            const who = [judgeName(j.agent), j.model]
              .filter(Boolean)
              .map((part) => sanitizeDisplayText(String(part)))
              .filter(Boolean)
              .join(' · ');
            const longReason = j.reason.length > 360 || j.reason.split('\n').length > 6;
            return (
              <View style={styles.listGap}>
                <View style={styles.inlineRow}>
                  <StatusDot tone={verdict.tone} />
                  <View style={[styles.pill, { backgroundColor: colors.soft }]}>
                    <Text style={[styles.pillText, { color: colors.ink }]}>{verdict.label}</Text>
                  </View>
                  {who ? <Text style={styles.metaText}>{who}</Text> : null}
                  {j.sameAgent ? <Text style={styles.metaText}>{t('loop.ui.judge.sameAgent')}</Text> : null}
                  <View style={styles.spacer} />
                  <Text style={styles.metaText}>{clockOf(j.at) || sanitizeDisplayText(j.at)}</Text>
                </View>
                {j.reason ? (
                  <>
                    <Text numberOfLines={longReason && !judgeExpanded ? 6 : undefined} style={styles.infoText}>
                      {sanitizeDisplayText(j.reason)}
                    </Text>
                    {longReason ? (
                      <Pressable accessibilityRole="button" onPress={() => setJudgeExpanded((v) => !v)}>
                        <Text style={styles.linkText}>
                          {t(judgeExpanded ? 'loop.ui.round.fewer' : 'loop.ui.round.wholeAnswer')}
                        </Text>
                      </Pressable>
                    ) : null}
                  </>
                ) : null}
              </View>
            );
          })() : (
            <Text style={styles.metaText}>
              {t('loop.ui.judge.title')} · {t('loop.ui.judge.waiting')}
            </Text>
          )}
        </View>
      ) : null}

      {report.improvements.total > 0 || loop.improveEnd ? (
        <View style={styles.card} testID="loop-report-lenses">
          <View style={styles.inlineRow}>
            <Text style={styles.cardTitle}>{t('loop.ui.improve.title')}</Text>
            <View style={styles.spacer} />
            {report.improvements.total > 0 ? (
              <Text style={styles.metaText}>
                {t('loop.ui.report.metric.improveKept', {
                  kept: report.improvements.kept,
                  total: report.improvements.total,
                })}
              </Text>
            ) : null}
          </View>
          {report.improvements.total > 0 ? (
            <View style={styles.chipWrap}>
              {report.improvements.items.map((item) => {
                const chip = improvementChip(item, t);
                const colors = toneColors(palette, chip.tone);
                const key = improvementKey(item);
                return (
                  <Pressable
                    key={key}
                    accessibilityRole="button"
                    onPress={() => onJumpToTurn(key)}
                    style={({ pressed }) => [styles.lensPill, pressed && styles.pressedSoft]}
                  >
                    <StatusDot tone={chip.tone} />
                    <Text style={styles.lensPillName}>{improvementName(loop, item, t)}</Text>
                    <View style={[styles.pill, { backgroundColor: colors.soft }]}>
                      <Text style={[styles.pillText, { color: colors.ink }]}>{chip.label}</Text>
                    </View>
                    {item.changedFiles > 0 ? (
                      <Text style={styles.monoMeta}>
                        <Text style={{ color: palette.success }}>+{item.added}</Text>{' '}
                        <Text style={{ color: palette.danger }}>−{item.removed}</Text>
                      </Text>
                    ) : null}
                  </Pressable>
                );
              })}
            </View>
          ) : null}
          {report.improvements.keptNotes.length > 0 ? (
            <View style={styles.listGap}>
              {report.improvements.keptNotes.map((note) => (
                <Pressable
                  key={note.turn.key}
                  accessibilityRole="button"
                  onPress={() => onJumpToTurn(note.turn.key)}
                  style={({ pressed }) => [pressed && styles.pressedSoft]}
                >
                  <Text style={styles.meta}>
                    <Text style={styles.linkInline}>{improvementName(loop, note, t)}</Text> · {sanitizeDisplayText(note.summary)}
                  </Text>
                </Pressable>
              ))}
            </View>
          ) : null}
          {loop.improveEnd ? (
            <Text style={styles.metaText}>
              {t('loop.ui.improve.title')} · {improveEndWords(loop.improveEnd, t)}
            </Text>
          ) : null}
        </View>
      ) : null}

      {report.changes.uniqueFiles.length > 0 ? (
        <AggregatedFilesCard
          files={report.changes.uniqueFiles}
          extraUnlisted={report.changes.extraUnlisted}
          added={report.changes.added}
          removed={report.changes.removed}
          onOpenFile={onOpenFile}
        />
      ) : null}
    </View>
  );
});

function ConclusionCard({
  loop,
  conclusion,
  onJumpToTurn,
}: {
  loop: MobileLoop;
  conclusion: MobileLoopConclusion;
  onJumpToTurn: (turnKey: string) => void;
}) {
  const styles = useStyles(makeStyles);
  const [expanded, setExpanded] = useState(false);
  const label = turnLabel(conclusion.turn, loop, t);
  const isLong = conclusion.answer.length > 900 || conclusion.answer.split('\n').length > 14;

  return (
    <View style={styles.card}>
      <View style={styles.inlineRow}>
        <Text style={styles.cardTitle}>{t('loop.ui.report.conclusionTitle')}</Text>
        <Text style={styles.metaText}>
          {label.name} · {label.kind}
        </Text>
        <View style={styles.spacer} />
        <Pressable accessibilityRole="button" onPress={() => onJumpToTurn(conclusion.turn.key)}>
          <Text style={styles.linkText}>{t('loop.ui.report.fromTurn', { name: label.name })} →</Text>
        </Pressable>
      </View>
      <View style={isLong && !expanded ? styles.markdownCut : undefined}>
        <AssistantMarkdown text={sanitizeDisplayText(conclusion.answer)} compact selectable />
      </View>
      {isLong ? (
        <Pressable accessibilityRole="button" onPress={() => setExpanded((v) => !v)}>
          <Text style={styles.linkText}>{t(expanded ? 'loop.ui.round.fewer' : 'loop.ui.round.wholeAnswer')}</Text>
        </Pressable>
      ) : null}
    </View>
  );
}

function AggregatedFilesCard({
  files,
  extraUnlisted,
  added,
  removed,
  onOpenFile,
}: {
  files: readonly AggregatedFile[];
  extraUnlisted: number;
  added: number;
  removed: number;
  onOpenFile?: (filePath: string, runId?: string | null) => void;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const [query, setQuery] = useState('');
  const [showAll, setShowAll] = useState(false);

  const indexed = useMemo(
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
    if (!activeQuery) return indexed;
    return indexed.filter((entry) => entry.pathLower.includes(activeQuery) || entry.oldPathLower.includes(activeQuery));
  }, [activeQuery, indexed]);
  const shown = showAll || activeQuery !== '' ? filtered : filtered.slice(0, AGGREGATED_FILES_LIMIT);
  const totalCount = files.length + extraUnlisted;

  return (
    <View style={styles.card} testID="loop-report-files">
      <View style={styles.inlineRow}>
        <Text style={styles.cardTitle}>{t('loop.ui.report.filesTitle')}</Text>
        <Text style={styles.monoMeta}>{totalCount}</Text>
        <Text style={styles.metaText}>{t('loop.ui.report.filesKeptNote')}</Text>
        <View style={styles.spacer} />
        <Text style={styles.monoMeta}>
          <Text style={{ color: palette.success }}>+{added}</Text>{' '}
          <Text style={{ color: palette.danger }}>−{removed}</Text>
        </Text>
      </View>
      <DiffBar added={added} removed={removed} />

      {searchVisible ? (
        <View style={styles.searchWrap}>
          <TextInput
            testID="loop-report-files-search"
            style={styles.searchInput}
            value={query}
            onChangeText={setQuery}
            placeholder={t('loop.ui.report.filesSearch')}
            placeholderTextColor={palette.textFaint}
            accessibilityLabel={t('loop.ui.report.filesSearch')}
            autoCapitalize="none"
            autoCorrect={false}
          />
          {query.length > 0 ? (
            <Pressable
              testID="loop-report-files-clear"
              accessibilityRole="button"
              accessibilityLabel={t('common.close')}
              hitSlop={spacing.md}
              onPress={() => setQuery('')}
              style={({ pressed }) => [styles.searchClear, pressed && styles.pressedSoft]}
            >
              <Icon name="close" color={palette.textMuted} size={15} />
            </Pressable>
          ) : null}
        </View>
      ) : null}

      {shown.length === 0 ? (
        <Text style={styles.metaText}>{t('loop.ui.report.filesNoMatch')}</Text>
      ) : (
        <View style={styles.listGap}>
          {shown.map(({ file, parts: { dir, name } }) => {
            const statusColor =
              file.status === 'A' ? palette.success : file.status === 'D' ? palette.danger : palette.accent;
            const row = (
              <View style={styles.fileRow}>
                <Text style={[styles.fileStatus, { color: statusColor }]}>{file.status}</Text>
                <Text numberOfLines={1} ellipsizeMode="middle" style={styles.filePath}>
                  {file.status === 'R' && file.oldPath ? (
                    <>
                      <Text style={styles.fileDir}>{sanitizeDisplayText(file.oldPath)} → </Text>
                      <Text style={styles.fileName}>{sanitizeDisplayText(file.path)}</Text>
                    </>
                  ) : (
                    <>
                      {dir ? <Text style={styles.fileDir}>{sanitizeDisplayText(dir)}</Text> : null}
                      <Text style={styles.fileName}>{sanitizeDisplayText(name)}</Text>
                    </>
                  )}
                </Text>
                {file.turnKeys.length > 1 ? (
                  <View style={styles.tag}>
                    <Text style={styles.tagText}>{t('loop.ui.report.fileTurns', { count: file.turnKeys.length })}</Text>
                  </View>
                ) : null}
                {file.added !== undefined ? (
                  <Text style={[styles.monoMeta, { color: palette.success }]}>+{file.added}</Text>
                ) : null}
                {file.removed !== undefined ? (
                  <Text style={[styles.monoMeta, { color: palette.danger }]}>−{file.removed}</Text>
                ) : null}
              </View>
            );
            if (!onOpenFile || file.status === 'D') {
              return <View key={file.path}>{row}</View>;
            }
            return (
              <Pressable
                key={file.path}
                accessibilityRole="button"
                onPress={() => onOpenFile(file.path, file.latestRunId)}
                style={({ pressed }) => [styles.filePressable, pressed && styles.pressedSoft]}
              >
                {row}
              </Pressable>
            );
          })}
        </View>
      )}

      {filtered.length > AGGREGATED_FILES_LIMIT && activeQuery === '' ? (
        <Pressable accessibilityRole="button" onPress={() => setShowAll((v) => !v)}>
          <Text style={styles.linkText}>
            {showAll
              ? t('loop.ui.round.fewer')
              : t('loop.ui.round.moreFiles', { count: filtered.length - AGGREGATED_FILES_LIMIT })}
          </Text>
        </Pressable>
      ) : null}
      {extraUnlisted > 0 ? (
        <Text style={styles.metaText}>{t('loop.ui.round.filesNotListed', { count: extraUnlisted })}</Text>
      ) : null}
    </View>
  );
}

/** Post-pass finish bar (MC-231 / MC-235 mobile parity): 1 Merge -> 2 Main Project/Release -> 3 Close Loop. */
export const LoopFinishBar = memo(function LoopFinishBar({
  loop,
  report,
  baseBranch,
  busy,
  mergeAction,
  mergeBlocked,
  mergeNote,
  canCheck,
  canResolve,
  canDiscard,
  canCloseLoop,
  onMerge,
  onResolve,
  onOpenChecks,
  onViewPane,
  onDiscard,
  onOpenWorkMap,
  onOpenFiles,
  onCloseLoop,
}: {
  loop: MobileLoop;
  report: MobileLoopReport;
  baseBranch?: string;
  busy: boolean;
  mergeAction: 'merge' | 'commitMerge' | null;
  mergeBlocked: boolean;
  mergeNote: string | null;
  canCheck: boolean;
  canResolve: boolean;
  canDiscard: boolean;
  canCloseLoop: boolean;
  onMerge?: () => void;
  onResolve?: () => void;
  onOpenChecks?: () => void;
  onViewPane: () => void;
  onDiscard?: () => void;
  onOpenWorkMap?: () => void;
  onOpenFiles?: () => void;
  onCloseLoop?: () => void;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const [handoffVisited, setHandoffVisited] = useState(false);

  useEffect(() => {
    setHandoffVisited(false);
  }, [loop.id]);

  const { review } = report;
  const open = review === 'open';
  const merges = open && mergeAction !== null && onMerge !== undefined;
  const knownBase = sanitizeDisplayText((loop.mergedBaseBranch || baseBranch || '').trim());
  const base = knownBase || 'main';
  const hasHandoff = Boolean(onOpenWorkMap || onOpenFiles);
  const steps = finishStepStates(open, hasHandoff, handoffVisited);

  const words = open
    ? t('loop.ui.finish.open', { base })
    : review === 'merged'
      ? t('loop.ui.detail.merged', { sha: sanitizeDisplayText((loop.mergedCommit ?? '').slice(0, 8)) })
      : review === 'closed'
        ? t('loop.ui.detail.reviewClosed')
        : t(loop.bot ? 'loop.ui.finish.noChanges' : 'loop.ui.finish.inPlace');

  const stepTone = (state: 'done' | 'now' | 'later') => {
    if (state === 'done') return { bg: palette.doneSoft, ink: palette.success };
    if (state === 'now') return { bg: palette.runSoft, ink: palette.accent };
    return { bg: palette.surfaceRaised, ink: palette.textMuted };
  };

  return (
    <View style={styles.card} testID="loop-finish-bar">
      {review !== null && review !== 'closed' ? (
        <View style={styles.chipWrap}>
          {(() => {
            const c = stepTone(steps.merge);
            return (
              <View style={[styles.pill, { backgroundColor: c.bg }]}>
                <Text style={[styles.pillText, { color: c.ink }]}>
                  {steps.merge === 'done' ? '✓ ' : '1. '}
                  {t('loop.ui.finish.stepMerge')}
                </Text>
              </View>
            );
          })()}
          {steps.release !== null
            ? (() => {
                const c = stepTone(steps.release);
                return (
                  <View style={[styles.pill, { backgroundColor: c.bg }]}>
                    <Text style={[styles.pillText, { color: c.ink }]}>
                      {steps.release === 'done' ? '✓ ' : '2. '}
                      {t('loop.ui.finish.stepRelease')}
                    </Text>
                  </View>
                );
              })()
            : null}
          {(() => {
            const c = stepTone(steps.close);
            return (
              <View style={[styles.pill, { backgroundColor: c.bg }]}>
                <Text style={[styles.pillText, { color: c.ink }]}>
                  {hasHandoff ? '3. ' : '2. '}
                  {t('loop.ui.detail.closeLoop')}
                </Text>
              </View>
            );
          })()}
        </View>
      ) : null}

      <Text style={styles.infoText}>{words}</Text>

      {!open && review === 'merged' && hasHandoff ? (
        <Text style={styles.meta}>
          {knownBase ? t('loop.ui.finish.mergedNext', { base: knownBase }) : t('loop.ui.finish.mergedNextGeneric')}
        </Text>
      ) : null}

      {!open && canCloseLoop ? <Text style={styles.metaText}>{t('loop.ui.finish.closeNote')}</Text> : null}

      {open && mergeNote ? (
        <View style={styles.warnInline}>
          <StatusDot tone="wait" />
          <Text style={styles.warnInlineText}>{mergeNote}</Text>
        </View>
      ) : null}

      <View style={styles.actions}>
        {merges ? (
          <Button
            compact
            tone={canResolve ? 'neutral' : 'primary'}
            label={t(
              canResolve
                ? 'loop.ui.detail.mergeAgain'
                : mergeAction === 'commitMerge'
                  ? 'loop.ui.detail.commitMerge'
                  : 'loop.ui.detail.merge',
            )}
            disabled={busy || mergeBlocked}
            onPress={onMerge}
          />
        ) : null}
        {open && canResolve && onResolve ? (
          <Button compact tone="primary" label={t('loop.ui.detail.resolve')} disabled={busy} onPress={onResolve} />
        ) : null}
        {open && canCheck && onOpenChecks ? (
          <Button compact label={t('loop.ui.finish.checks')} disabled={busy} onPress={onOpenChecks} />
        ) : null}
        {open ? (
          <Button
            compact
            tone={merges ? 'neutral' : 'primary'}
            label={t('loop.ui.detail.reviewOpen')}
            onPress={onViewPane}
          />
        ) : null}
        {open && canDiscard && onDiscard ? (
          <Button compact tone="danger" label={t('loop.ui.action.discard')} disabled={busy} onPress={onDiscard} />
        ) : null}
        {!open && onOpenWorkMap ? (
          <Button
            compact
            label={t('loop.ui.finish.openWorkMap')}
            disabled={busy}
            onPress={() => {
              setHandoffVisited(true);
              onOpenWorkMap();
            }}
          />
        ) : null}
        {!open && onOpenFiles ? (
          <Button
            compact
            label={t('phone.files.title')}
            disabled={busy}
            onPress={() => {
              setHandoffVisited(true);
              onOpenFiles();
            }}
          />
        ) : null}
        {!open && canCloseLoop && onCloseLoop ? (
          <Button compact tone="primary" label={t('loop.ui.detail.closeLoop')} disabled={busy} onPress={onCloseLoop} />
        ) : null}
      </View>
    </View>
  );
});

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    card: {
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: radius.card,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.md,
      padding: spacing.xl,
    },
    cardTitle: { color: palette.text, fontSize: 14, fontWeight: '700' },
    sectionLabel: { color: palette.textFaint, fontSize: 11.5, fontWeight: '700', letterSpacing: 0.3 },
    inlineRow: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    spacer: { flex: 1 },
    listGap: { gap: spacing.sm },
    chipWrap: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    pill: { borderRadius: radius.round, paddingHorizontal: spacing.md, paddingVertical: spacing.xs },
    pillText: { fontSize: 11.5, fontWeight: '700' },
    tag: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.round,
      borderWidth: StyleSheet.hairlineWidth,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.xs,
    },
    tagText: { color: palette.textMuted, fontSize: 11, fontWeight: '600' },
    meta: { color: palette.textMuted, fontSize: 12.5, lineHeight: 18 },
    metaText: { color: palette.textFaint, fontSize: 12 },
    monoMeta: { ...monoText, color: palette.textMuted, fontSize: 11.5 },
    monoLine: { ...monoText, color: palette.textMuted, fontSize: 11.5 },
    infoBox: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.xs,
      padding: spacing.md,
    },
    infoText: { color: palette.text, fontSize: 13, lineHeight: 19 },
    linkText: { color: palette.accent, fontSize: 12.5, fontWeight: '600' },
    linkInline: { color: palette.accent, fontWeight: '600' },
    pressedSoft: { opacity: 0.72 },
    diffBar: {
      backgroundColor: palette.track,
      borderRadius: radius.round,
      flexDirection: 'row',
      height: 5,
      overflow: 'hidden',
      width: '100%',
    },
    diffBarPart: { height: '100%' },
    meterTrack: {
      backgroundColor: palette.track,
      borderRadius: radius.round,
      flexDirection: 'row',
      height: 6,
      overflow: 'hidden',
      width: '100%',
    },
    meterFill: { height: '100%' },
    metricsGrid: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.md },
    metricTile: {
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: radius.lg,
      borderWidth: StyleSheet.hairlineWidth,
      flexBasis: '47%',
      flexGrow: 1,
      gap: spacing.sm,
      padding: spacing.lg,
    },
    metricTileWide: { flexBasis: '100%' },
    metricFigure: { color: palette.text, fontSize: 16, fontWeight: '700', fontVariant: ['tabular-nums'] },
    metricSub: { color: palette.textMuted, fontSize: 11.5 },
    finalWrap: {
      borderTopColor: palette.border,
      borderTopWidth: StyleSheet.hairlineWidth,
      gap: spacing.lg,
      marginTop: spacing.xs,
      paddingTop: spacing.lg,
    },
    finalPart: { gap: spacing.sm },
    stepButton: {
      alignItems: 'flex-start',
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.md,
      padding: spacing.md,
    },
    stepButtonBody: { flex: 1, gap: spacing.xs },
    stepButtonName: { color: palette.text, fontSize: 13, fontWeight: '700' },
    markdownCut: { maxHeight: 240, overflow: 'hidden' },
    checkRow: { alignItems: 'flex-start', flexDirection: 'row', gap: spacing.sm },
    checkMark: { fontSize: 13.5, fontWeight: '700', width: 16 },
    checkBody: { flex: 1, gap: spacing.xs },
    checkName: { color: palette.text, fontSize: 13.5, fontWeight: '600' },
    noteForm: { alignItems: 'flex-end', flexDirection: 'row', gap: spacing.sm },
    noteInput: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      color: palette.text,
      flex: 1,
      fontSize: 13.5,
      maxHeight: 96,
      minHeight: 38,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.sm,
    },
    noteCounter: {
      ...monoText,
      color: palette.textFaint,
      fontSize: 11,
      textAlign: 'right',
    },
    lensPill: {
      alignItems: 'center',
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.round,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.sm,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.xs,
    },
    lensPillName: { color: palette.text, fontSize: 12, fontWeight: '600' },
    searchWrap: {
      alignItems: 'center',
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.sm,
      paddingHorizontal: spacing.lg,
    },
    searchInput: {
      color: palette.text,
      flex: 1,
      fontSize: 13,
      paddingVertical: spacing.sm,
    },
    searchClear: { padding: spacing.xs },
    filePressable: { borderRadius: radius.sm, paddingVertical: spacing.xs },
    fileRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.sm },
    fileStatus: { ...monoText, fontSize: 11.5, fontWeight: '700', width: 14 },
    filePath: { ...monoText, flex: 1, fontSize: 11.5 },
    fileDir: { color: palette.textFaint },
    fileName: { color: palette.text, fontWeight: '600' },
    actions: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.md, marginTop: spacing.xs },
    warnInline: {
      alignItems: 'center',
      backgroundColor: palette.waitSoft,
      borderColor: palette.wait,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.sm,
      padding: spacing.md,
    },
    warnInlineText: { color: palette.warning, flex: 1, fontSize: 12.5, fontWeight: '600', lineHeight: 18 },
  });
