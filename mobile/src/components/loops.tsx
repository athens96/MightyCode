import { memo, useState } from 'react';
import { Pressable, StyleSheet, Text, View } from 'react-native';
import { router } from 'expo-router';
import { describeError } from '@/api/client';
import type { MobileLoop, MobileLoopJudgement, MobileLoopRound } from '@/api/types';
import { AssistantMarkdown } from '@/components/assistant-markdown';
import { Icon } from '@/components/icons';
import { DiffBar, clockOf } from '@/components/loop-report';
import { ConfirmDialog } from '@/components/sheets';
import { StatusDot } from '@/components/status-dot';
import { Button } from '@/components/ui';
import { useNow } from '@/hooks/use-now';
import { t } from '@/lib/i18n';
import { splitFilePath } from '@/lib/loop-report';
import {
  activeLoopForPane,
  answerLine,
  criterionTitle,
  drivenMinutes,
  failedCriterionLabel,
  firstFailingCriterion,
  formatDurationMs,
  formatMinutes,
  formatUsd,
  guardFlagWords,
  hasGuardFlags,
  isFinished,
  iterationProgress,
  judgeName,
  loopRowDetail,
  meterFraction,
  parseLoop,
  planDone,
  progressLine,
  ranLong,
  rowChip,
  sanitizeDisplayText,
  turnLabel,
  unreadAgentNotesCount,
  useKindLabel,
  verdictChip,
  type LoopTurn,
} from '@/lib/loops';
import { useHostsStore } from '@/store/hosts';
import { useHostClient } from '@/store/live';
import { refreshLoops, useLoopsStore } from '@/store/loops';
import { showToast } from '@/store/toast';
import { monoText, radius, spacing, toneColors, usePalette, useStyles, type Palette } from '@/theme';

const LIST_RADIUS = 18;
const STEP_MARKS: Readonly<Record<string, string>> = { completed: '✓', in_progress: '▸', cancelled: '–' };
const MAX_SHOWN_SAID = 4;
const MAX_SHOWN_FILES = 12;

/**
 * One loop in a grouped list: circular status dot, title, workspace/@bot/unread-note pills, state label,
 * live detail line, iteration meter + cost, and a time warning pill when driven past `maxMinutes`.
 * Uniform borders, never a coloured edge.
 */
export const LoopRow = memo(function LoopRow({
  hostId,
  loop,
  storedAt,
  first,
  last,
}: {
  hostId: string;
  loop: MobileLoop;
  /** MC-545: the loop was kept from an earlier run, received then: its clock stands there. */
  storedAt?: number | undefined;
  first: boolean;
  last: boolean;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const clock = useNow(15_000, storedAt === undefined && loop.state === 'running');
  const now = storedAt ?? clock;
  const chip = rowChip(loop, Boolean(loop.paneOpen), t);
  const { detail, cost } = loopRowDetail(loop, t, now);
  const safeTitle = sanitizeDisplayText(loop.title);
  const safeDetail = sanitizeDisplayText(detail);
  const long = ranLong(loop, now);
  const elapsed = drivenMinutes(loop, now);
  const unreadNotes = unreadAgentNotesCount(loop);
  const finished = isFinished(loop);
  const progress = iterationProgress(loop);
  const share = meterFraction(progress.current, progress.max);
  const meterColor =
    finished && loop.state === 'passed'
      ? palette.done
      : share >= 0.8 && !finished
        ? palette.wait
        : palette.accent;

  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={t('phone.loops.rowLabel', { title: safeTitle, state: chip.label, detail: safeDetail })}
      onPress={() => router.push(`/host/${hostId}/loop/${encodeURIComponent(loop.id)}`)}
      style={({ pressed }) => [styles.row, first && styles.first, last && styles.last, pressed && styles.pressed]}
    >
      {first ? null : <View style={styles.rule} />}
      <View style={styles.dotWrap}>
        <StatusDot tone={chip.tone} />
      </View>
      <View style={styles.body}>
        <View style={styles.headLine}>
          <Text numberOfLines={1} style={styles.title}>
            {safeTitle}
          </Text>
          <View style={styles.spacer} />
          <Text style={[styles.stateWord, { color: toneColors(palette, chip.tone).ink }]}>{chip.label}</Text>
        </View>
        {loop.bot || loop.workspace || loop.computer || unreadNotes > 0 ? (
          <View style={styles.tagRow}>
            {loop.computer ? (
              <View style={styles.tag} testID="loop-row-computer">
                <Text numberOfLines={1} style={styles.tagText}>
                  {t('remote.mirror.server', { name: sanitizeDisplayText(loop.computer) })}
                </Text>
              </View>
            ) : null}
            {loop.bot ? (
              <View style={styles.tag}>
                <Text numberOfLines={1} style={styles.tagText}>
                  @{sanitizeDisplayText(loop.bot)}
                </Text>
              </View>
            ) : null}
            {loop.workspace ? (
              <View style={styles.tag}>
                <Text numberOfLines={1} style={styles.tagText}>
                  {sanitizeDisplayText(loop.workspace)}
                </Text>
              </View>
            ) : null}
            {unreadNotes > 0 ? (
              <View style={[styles.pill, { backgroundColor: palette.runSoft }]}>
                <Text numberOfLines={1} style={[styles.pillText, { color: palette.accent }]}>
                  {t('loop.ui.notes.title')} · {unreadNotes}
                </Text>
              </View>
            ) : null}
          </View>
        ) : null}
        <Text numberOfLines={2} style={styles.line}>
          {safeDetail}
        </Text>
        <View style={styles.meterRow}>
          <View style={styles.meterTrack}>
            <View style={[styles.meterFill, { backgroundColor: meterColor, width: `${Math.round(share * 100)}%` }]} />
          </View>
          <Text style={styles.monoMeta}>{cost}</Text>
        </View>
        {long ? (
          <View style={styles.longChip}>
            <StatusDot tone="wait" />
            <Text numberOfLines={1} style={styles.longChipText}>
              {t('loop.ui.long.short', { time: formatMinutes(elapsed, t) })}
            </Text>
          </View>
        ) : null}
      </View>
    </Pressable>
  );
});

/** One judge verdict inside a turn or standalone before any turn. */
export function JudgementCard({ judgement }: { judgement: MobileLoopJudgement }) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const verdict = verdictChip(judgement, t);
  const colors = toneColors(palette, verdict.tone);
  const agent = [judgeName(judgement.agent), judgement.model]
    .filter(Boolean)
    .map((part) => sanitizeDisplayText(String(part)))
    .filter(Boolean)
    .join(' · ');
  return (
    <View style={styles.judgementCard}>
      <View style={styles.inlineRow}>
        <StatusDot tone={verdict.tone} />
        <View style={[styles.pill, { backgroundColor: colors.soft }]}>
          <Text style={[styles.pillText, { color: colors.ink }]}>{verdict.label}</Text>
        </View>
        {agent ? (
          <Text numberOfLines={1} style={styles.metaText}>
            {agent}
          </Text>
        ) : null}
        {judgement.sameAgent ? <Text style={styles.metaText}>{t('loop.ui.judge.sameAgent')}</Text> : null}
        <View style={styles.spacer} />
        <Text style={styles.metaText}>{clockOf(judgement.at) || sanitizeDisplayText(judgement.at)}</Text>
      </View>
      {judgement.reason ? <Text style={styles.bodyText}>{sanitizeDisplayText(judgement.reason)}</Text> : null}
    </View>
  );
}

/**
 * Collapsible per-turn record for an iteration or improvement: summary header + failed/judge pills when closed,
 * inverted-pyramid details (Result with Markdown, Judgements, Changed files, Why, Plan with meter, Work) when opened.
 */
export const LoopRoundCard = memo(function LoopRoundCard({
  loop,
  turn,
  why,
  round,
  open,
  now,
  onToggle,
  onReveal,
  onOpenFile,
}: {
  loop: MobileLoop;
  turn: LoopTurn;
  why: string;
  round: MobileLoopRound | null;
  open: boolean;
  now: number;
  onToggle: (turnKey: string) => void;
  onReveal?: (runId: string | null) => void;
  onOpenFile?: (filePath: string, runId?: string | null) => void;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const [showAsked, setShowAsked] = useState(false);
  const [showAllSaid, setShowAllSaid] = useState(false);
  const [showWholeAnswer, setShowWholeAnswer] = useState(false);
  const [showAllFiles, setShowAllFiles] = useState(false);

  const { name, kind, chip } = turnLabel(turn, loop, t);
  const chipColors = toneColors(palette, chip.tone);
  const it = turn.it;
  const end = it.finishedAt ? Date.parse(it.finishedAt) : turn.running ? now : NaN;
  const start = it.startedAt ? Date.parse(it.startedAt) : NaN;
  const took = !Number.isNaN(start) && !Number.isNaN(end) && end >= start ? formatDurationMs(end - start) : null;
  const flaky = turn.kind === 'iteration' ? (turn.it.flaky ?? []) : [];
  const flags = turn.kind === 'improvement' ? (turn.it.flags ?? []) : [];
  const failed = it.failed ?? [];
  const line = answerLine(round?.answer ?? '');
  const plan = planDone(round);
  const planPct = plan.all > 0 ? Math.round((plan.done / plan.all) * 100) : 0;
  const lacking = turn.judgements[0]?.verdict === 'notMet' ? answerLine(turn.judgements[0].reason) : '';
  const judgeUnavailable = turn.judgements[0]?.verdict === 'unavailable' ? answerLine(turn.judgements[0].reason) : '';
  const fileCount = round && round.files.length > 0 ? round.files.length + round.more : it.changedFiles;
  const uses = round ? Object.entries(round.uses).sort((a, b) => b[1] - a[1]) : [];
  const shownSaid = round ? (showAllSaid ? round.said : round.said.slice(-MAX_SHOWN_SAID)) : [];
  const shownFiles = round ? (showAllFiles ? round.files : round.files.slice(0, MAX_SHOWN_FILES)) : [];
  const longAnswer = Boolean(round && (round.answer.length > 900 || round.answer.split('\n').length > 14));

  return (
    <View style={[styles.roundCard, turn.running && styles.roundCardRunning]}>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        onPress={() => onToggle(turn.key)}
        style={({ pressed }) => [styles.roundHead, pressed && styles.pressedSoft]}
      >
        <Icon name={open ? 'chevronDown' : 'chevronRight'} color={palette.textMuted} size={14} strokeWidth={2.4} />
        <StatusDot tone={chip.tone} />
        <Text style={styles.roundName}>{name}</Text>
        <Text style={styles.roundKind}>{kind}</Text>
        <View style={[styles.pill, { backgroundColor: chipColors.soft }]}>
          <Text style={[styles.pillText, { color: chipColors.ink }]}>{chip.label}</Text>
        </View>
        <View style={styles.spacer} />
        {took ? <Text style={styles.metaText}>{took}</Text> : null}
        <Text style={styles.monoMeta}>{formatUsd(it.costUsd)}</Text>
      </Pressable>

      {fileCount > 0 || (onReveal && loop.paneOpen) ? (
        <View style={styles.roundSubMeta}>
          {fileCount > 0 ? (
            <>
              <Text style={styles.metaText}>{t('loop.ui.iteration.changedFiles', { count: fileCount })}</Text>
              <View style={styles.inlineDiffBarWrap}>
                <DiffBar added={it.added} removed={it.removed} />
              </View>
              <Text style={[styles.monoMeta, { color: palette.success }]}>+{it.added}</Text>
              <Text style={[styles.monoMeta, { color: palette.danger }]}>−{it.removed}</Text>
            </>
          ) : null}
          <View style={styles.spacer} />
          {onReveal && loop.paneOpen ? (
            <Pressable accessibilityRole="button" onPress={() => onReveal(turn.runId)}>
              <Text style={styles.linkText}>{t('loop.ui.action.viewInPane')} →</Text>
            </Pressable>
          ) : null}
        </View>
      ) : null}

      {failed.length > 0 ||
      flags.length > 0 ||
      flaky.length > 0 ||
      (!open && (line || lacking || judgeUnavailable || plan.all > 0)) ? (
        <View style={styles.roundSummaryWrap}>
          <View style={styles.chipWrap}>
            {flaky.length > 0 ? (
              <View style={[styles.pill, { backgroundColor: palette.waitSoft }]}>
                <Text style={[styles.pillText, { color: palette.warning }]}>
                  {t('loop.ui.iteration.flaky', { count: flaky.length })}
                </Text>
              </View>
            ) : null}
            {failed.map((id) => (
              <View key={id} style={[styles.pill, { backgroundColor: palette.dangerSurface }]}>
                <Text style={[styles.pillText, { color: palette.danger }]}>
                  ✗ {failedCriterionLabel(id, loop.criteria)}
                </Text>
              </View>
            ))}
            {flags.map((flag) => (
              <View key={flag} style={[styles.pill, { backgroundColor: palette.dangerSurface }]}>
                <Text style={[styles.pillText, { color: palette.danger }]}>✗ {guardFlagWords(flag, t)}</Text>
              </View>
            ))}
          </View>
          {!open && lacking ? (
            <View style={[styles.pill, { backgroundColor: palette.waitSoft }]}>
              <Text numberOfLines={2} style={[styles.pillText, { color: palette.warning }]}>
                {t('loop.ui.round.lacking', { reason: sanitizeDisplayText(lacking) })}
              </Text>
            </View>
          ) : null}
          {!open && judgeUnavailable ? (
            <View style={[styles.pill, { backgroundColor: palette.waitSoft }]}>
              <Text numberOfLines={2} style={[styles.pillText, { color: palette.warning }]}>
                {t('loop.ui.round.judgeUnavailable', { reason: sanitizeDisplayText(judgeUnavailable) })}
              </Text>
            </View>
          ) : null}
          {!open &&
            (line ? (
              <Text numberOfLines={2} style={styles.line}>
                {sanitizeDisplayText(line)}
              </Text>
            ) : plan.all > 0 ? (
              <Text style={styles.line}>{t('loop.ui.round.planCount', { done: plan.done, all: plan.all })}</Text>
            ) : null)}
        </View>
      ) : null}

      {open ? (
        <View style={styles.roundBody}>
          {round ? (
            <>
              <View style={styles.roundSection}>
                <Text style={styles.sectionLabel}>{t('loop.ui.round.result')}</Text>
                {round.checks.length > 0 ? (
                  <View style={styles.listGap}>
                    {round.checks.map((check) => {
                      const mark = check.passed === true ? '✓' : check.passed === false ? '✗' : '◌';
                      const color =
                        check.passed === true
                          ? palette.success
                          : check.passed === false
                            ? palette.danger
                            : palette.textMuted;
                      const dur = formatDurationMs(check.durationMs);
                      return (
                        <View key={check.id} style={styles.checkRow}>
                          <Text style={[styles.stepMark, { color }]}>{mark}</Text>
                          <View style={styles.checkBody}>
                            <View style={styles.inlineRow}>
                              <Text style={styles.checkName}>{failedCriterionLabel(check.id, loop.criteria)}</Text>
                              <View style={styles.spacer} />
                              {dur ? <Text style={styles.metaText}>{dur}</Text> : null}
                            </View>
                            {check.summary ? (
                              <Text style={styles.line}>{sanitizeDisplayText(check.summary)}</Text>
                            ) : null}
                          </View>
                        </View>
                      );
                    })}
                  </View>
                ) : null}
                {round.answer ? (
                  <View style={styles.listGap}>
                    <View style={longAnswer && !showWholeAnswer ? styles.answerCut : undefined}>
                      <AssistantMarkdown text={sanitizeDisplayText(round.answer)} compact selectable />
                    </View>
                    {longAnswer ? (
                      <Pressable accessibilityRole="button" onPress={() => setShowWholeAnswer((v) => !v)}>
                        <Text style={styles.linkText}>
                          {t(showWholeAnswer ? 'loop.ui.round.fewer' : 'loop.ui.round.wholeAnswer')}
                        </Text>
                      </Pressable>
                    ) : null}
                  </View>
                ) : round.live ? (
                  <Text style={styles.metaText}>{t('loop.ui.round.working')}</Text>
                ) : round.checks.length === 0 ? (
                  <Text style={styles.metaText}>{t('loop.ui.round.noAnswer')}</Text>
                ) : null}
              </View>

              {turn.judgements.length > 0 ? (
                <View style={styles.roundSection}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.judge.title')}</Text>
                  <View style={styles.listGap}>
                    {turn.judgements.map((judgement, idx) => (
                      <JudgementCard key={`${judgement.at}:${idx}`} judgement={judgement} />
                    ))}
                  </View>
                </View>
              ) : null}

              <View style={styles.roundSection}>
                <View style={styles.inlineRow}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.round.changes')}</Text>
                  {round.files.length > 0 ? (
                    <Text style={styles.metaText}>{round.files.length + round.more}</Text>
                  ) : null}
                </View>
                {round.files.length === 0 ? (
                  <Text style={styles.metaText}>
                    {t(round.live ? 'loop.ui.round.noChangesYet' : 'loop.ui.round.noChanges')}
                  </Text>
                ) : (
                  <View style={styles.listGap}>
                    {shownFiles.map((file) => {
                      const statusColor =
                        file.status === 'A'
                          ? palette.success
                          : file.status === 'D'
                            ? palette.danger
                            : palette.accent;
                      const { dir, name: fileName } = splitFilePath(file.path);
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
                                <Text style={styles.fileName}>{sanitizeDisplayText(fileName)}</Text>
                              </>
                            )}
                          </Text>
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
                          onPress={() => onOpenFile(file.path, turn.runId)}
                          style={({ pressed }) => [pressed && styles.pressedSoft]}
                        >
                          {row}
                        </Pressable>
                      );
                    })}
                    {round.files.length > MAX_SHOWN_FILES ? (
                      <Pressable accessibilityRole="button" onPress={() => setShowAllFiles((v) => !v)}>
                        <Text style={styles.linkText}>
                          {showAllFiles
                            ? t('loop.ui.round.fewer')
                            : t('loop.ui.round.moreFiles', { count: round.files.length - MAX_SHOWN_FILES })}
                        </Text>
                      </Pressable>
                    ) : null}
                    {round.more > 0 ? (
                      <Text style={styles.metaText}>{t('loop.ui.round.filesNotListed', { count: round.more })}</Text>
                    ) : null}
                  </View>
                )}
              </View>

              <View style={styles.processDivider}>
                <View style={styles.roundSection}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.round.why')}</Text>
                  <Text style={styles.bodyText}>{sanitizeDisplayText(why)}</Text>
                  {round.asked ? (
                    <Pressable accessibilityRole="button" onPress={() => setShowAsked((v) => !v)}>
                      <Text style={styles.linkText}>
                        {t(showAsked ? 'loop.ui.round.hideAsked' : 'loop.ui.round.showAsked')}
                      </Text>
                    </Pressable>
                  ) : null}
                  {showAsked && round.asked ? (
                    <Text style={styles.askedBox}>{sanitizeDisplayText(round.asked)}</Text>
                  ) : null}
                </View>

                <View style={styles.roundSection}>
                  <View style={styles.inlineRow}>
                    <Text style={styles.sectionLabel}>{t('loop.ui.round.plan')}</Text>
                    {plan.all > 0 ? (
                      <Text style={styles.metaText}>
                        {plan.done}/{plan.all}
                      </Text>
                    ) : null}
                  </View>
                  {plan.all === 0 ? (
                    <Text style={styles.metaText}>{t('loop.ui.round.noPlan')}</Text>
                  ) : (
                    <>
                      <View style={styles.meterTrack}>
                        <View
                          style={[
                            styles.meterFill,
                            {
                              backgroundColor: plan.done === plan.all ? palette.done : palette.accent,
                              width: `${planPct}%`,
                            },
                          ]}
                        />
                      </View>
                      <View style={styles.listGap}>
                        {round.plan.map((step, index) => {
                          const stepTook =
                            step.startedAt && step.endedAt
                              ? formatDurationMs(Date.parse(step.endedAt) - Date.parse(step.startedAt))
                              : null;
                          return (
                            <View key={`${index}:${step.text}`} style={styles.stepRow}>
                              <Text
                                style={[
                                  styles.stepMark,
                                  step.status === 'completed'
                                    ? { color: palette.success }
                                    : step.status === 'in_progress'
                                      ? { color: palette.accent }
                                      : { color: palette.textFaint },
                                ]}
                              >
                                {STEP_MARKS[step.status] ?? '○'}
                              </Text>
                              <Text style={styles.stepText}>{sanitizeDisplayText(step.text)}</Text>
                              {stepTook ? <Text style={styles.metaText}>{stepTook}</Text> : null}
                              {step.files > 0 ? (
                                <Text style={styles.metaText}>
                                  {t('loop.ui.iteration.changedFiles', { count: step.files })}
                                </Text>
                              ) : null}
                            </View>
                          );
                        })}
                      </View>
                    </>
                  )}
                </View>

                <View style={styles.roundSection}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.round.work')}</Text>
                  {uses.length > 0 || round.helpers.length > 0 ? (
                    <View style={styles.chipWrap}>
                      {uses.map(([useKind, count]) => (
                        <View key={useKind} style={styles.tag}>
                          <Text style={styles.tagText}>
                            {useKindLabel(useKind, t)} {count}
                          </Text>
                        </View>
                      ))}
                      {round.helpers.length > 0 ? (
                        <View style={styles.tag}>
                          <Text style={styles.tagText}>
                            {t('loop.ui.round.helpers', { count: round.helpers.length })}
                          </Text>
                        </View>
                      ) : null}
                    </View>
                  ) : null}
                  {round.said.length > MAX_SHOWN_SAID ? (
                    <Pressable accessibilityRole="button" onPress={() => setShowAllSaid((v) => !v)}>
                      <Text style={styles.linkText}>
                        {showAllSaid
                          ? t('loop.ui.round.fewer')
                          : t('loop.ui.round.earlier', { count: round.said.length - MAX_SHOWN_SAID })}
                      </Text>
                    </Pressable>
                  ) : null}
                  {shownSaid.map((entry, idx) => (
                    <View key={`${entry.at ?? ''}:${idx}`} style={styles.saidRow}>
                      {entry.at ? <Text style={styles.metaText}>{clockOf(entry.at)}</Text> : null}
                      <Text style={styles.saidText}>{sanitizeDisplayText(entry.text)}</Text>
                    </View>
                  ))}
                  {uses.length === 0 && round.said.length === 0 && round.helpers.length === 0 ? (
                    <Text style={styles.metaText}>{t('loop.ui.round.noWork')}</Text>
                  ) : null}
                </View>
              </View>
            </>
          ) : (
            <>
              <View style={styles.roundSection}>
                <Text style={styles.sectionLabel}>{t('loop.ui.round.why')}</Text>
                <Text style={styles.bodyText}>{sanitizeDisplayText(why)}</Text>
              </View>
              <Text style={styles.metaText}>
                {t(turn.running ? 'loop.ui.round.starting' : 'loop.ui.round.none')}
              </Text>
              {turn.judgements.length > 0 ? (
                <View style={styles.roundSection}>
                  <Text style={styles.sectionLabel}>{t('loop.ui.judge.title')}</Text>
                  <View style={styles.listGap}>
                    {turn.judgements.map((judgement, idx) => (
                      <JudgementCard key={`${judgement.at}:${idx}`} judgement={judgement} />
                    ))}
                  </View>
                </View>
              ) : null}
            </>
          )}
        </View>
      ) : null}
    </View>
  );
});

/**
 * Compact band at the top of a session pane driven by a running or paused loop (mobile parity with desktop LoopBand).
 */
export const PaneLoopBand = memo(function PaneLoopBand({
  hostId,
  sessionId,
}: {
  hostId: string;
  sessionId: string;
}) {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const loop = useLoopsStore((store) => activeLoopForPane(store.hosts[hostId]?.data?.loops, sessionId));
  const enabled = useLoopsStore((store) => store.hosts[hostId]?.data?.enabled === true);
  const applyRecord = useLoopsStore((store) => store.applyRecord);
  const client = useHostClient(hostId);
  const now = useNow(15_000, loop?.state === 'running');
  const [confirmStop, setConfirmStop] = useState(false);
  const [stopping, setStopping] = useState(false);

  if (!loop || (!enabled && loop.state !== 'running')) return null;

  const { current, max } = iterationProgress(loop);
  const doing = progressLine(loop, t, now);
  const failing = firstFailingCriterion(loop);
  const guarded = hasGuardFlags(loop);
  const long = ranLong(loop, now);
  const unreadNotes = unreadAgentNotesCount(loop);
  const safeTitle = sanitizeDisplayText(loop.title);
  const tone = loop.state === 'paused' ? 'wait' : 'run';

  const stop = () => {
    if (!client || stopping) return;
    setStopping(true);
    client
      .loopAction(loop.id, 'stop')
      .then((raw) => {
        const parsed = parseLoop(raw);
        if (parsed) applyRecord(hostId, parsed);
        showToast(t('phone.loops.toast.stopped'), 'success');
      })
      .catch((error: unknown) => showToast(describeError(error), 'error'))
      .finally(() => {
        setStopping(false);
        setConfirmStop(false);
        refreshLoops(hostId);
      });
  };

  const detailText = doing
    ? sanitizeDisplayText(doing)
    : failing
      ? `✗ ${criterionTitle(failing)}`
      : guarded
        ? guardFlagWords(loop.guard.flags[0]!, t)
        : '';

  return (
    <>
      <View
        testID="pane-loop-band"
        style={[styles.band, { backgroundColor: tone === 'wait' ? palette.waitSoft : palette.runSoft }]}
      >
        <View style={styles.bandHead}>
          <StatusDot tone={tone} />
          <Text style={styles.bandLabel}>{t('loop.ui.band.label')}</Text>
          <Text numberOfLines={1} style={styles.bandTitle}>
            {safeTitle}
          </Text>
          <Text style={styles.monoMeta}>{t('loop.ui.iterationRatio', { n: current, max })}</Text>
        </View>
        {detailText || long || unreadNotes > 0 ? (
          <View style={styles.chipWrap}>
            {detailText ? (
              <Text numberOfLines={1} style={styles.bandDetail}>
                {detailText}
              </Text>
            ) : null}
            {long ? (
              <View style={[styles.pill, { backgroundColor: palette.waitSoft }]}>
                <Text style={[styles.pillText, { color: palette.warning }]}>
                  {t('loop.ui.long.short', { time: formatMinutes(drivenMinutes(loop, now), t) })}
                </Text>
              </View>
            ) : null}
            {unreadNotes > 0 ? (
              <View style={[styles.pill, { backgroundColor: palette.surface }]}>
                <Text style={[styles.pillText, { color: palette.accent }]}>
                  {t('loop.ui.notes.title')} · {unreadNotes}
                </Text>
              </View>
            ) : null}
          </View>
        ) : null}
        <View style={styles.bandActions}>
          <Button
            compact
            label={`${t('loop.ui.band.view')} →`}
            onPress={() =>
              router.push(`/host/${encodeURIComponent(hostId)}/loop/${encodeURIComponent(loop.id)}`)
            }
          />
          <Button
            compact
            tone="danger"
            label={t('loop.ui.action.stop')}
            busy={stopping}
            disabled={!client || stopping}
            onPress={() => setConfirmStop(true)}
          />
        </View>
      </View>

      <ConfirmDialog
        visible={confirmStop}
        title={t('phone.loops.stopConfirmTitle')}
        description={t('phone.loops.stopConfirmBody', { title: safeTitle })}
        confirmLabel={t('loop.ui.action.stop')}
        destructive
        busy={stopping}
        onConfirm={stop}
        onCancel={() => setConfirmStop(false)}
      />
    </>
  );
});

/**
 * Dashboard strip shown when any paired host has active or paused loops; surfaces running/waiting counts
 * and any time warnings at a glance, opening the loops view on tap.
 */
export function LoopsSummaryBanner() {
  const palette = usePalette();
  const styles = useStyles(makeStyles);
  const hosts = useHostsStore((store) => store.hosts);
  const byHost = useLoopsStore((store) => store.hosts);

  const active: { hostId: string; loop: MobileLoop }[] = [];
  for (const host of hosts) {
    for (const loop of byHost[host.id]?.data?.loops ?? []) {
      if (loop.state === 'running' || loop.state === 'paused') active.push({ hostId: host.id, loop });
    }
  }
  const hasRunning = active.some(({ loop }) => loop.state === 'running');
  const now = useNow(30_000, hasRunning);
  if (active.length === 0) return null;

  const waiting = active.filter(({ loop }) => loop.state === 'paused').length;
  const longCount = active.filter(({ loop }) => ranLong(loop, now)).length;
  const tone = waiting > 0 || longCount > 0 ? 'wait' : 'run';
  const parts = [
    t('phone.loops.dashboardSummary', { active: active.length }),
    waiting > 0 ? t('phone.loops.dashboardWaiting', { count: waiting }) : '',
    longCount > 0 ? t('phone.loops.dashboardLong', { count: longCount }) : '',
  ].filter(Boolean);

  const open = () => {
    if (active.length === 1) {
      const only = active[0]!;
      router.push(`/host/${encodeURIComponent(only.hostId)}/loop/${encodeURIComponent(only.loop.id)}`);
    } else {
      router.push('/loops');
    }
  };

  return (
    <Pressable
      accessibilityRole="button"
      onPress={open}
      style={({ pressed }) => [
        styles.banner,
        { backgroundColor: tone === 'wait' ? palette.waitSoft : palette.runSoft },
        pressed && styles.pressedSoft,
      ]}
    >
      <StatusDot tone={tone} />
      <Text numberOfLines={2} style={styles.bannerText}>
        {parts.join(' · ')}
      </Text>
      <Icon name="chevronRight" color={palette.textMuted} size={16} />
    </Pressable>
  );
}

const makeStyles = (palette: Palette) =>
  StyleSheet.create({
    row: {
      alignItems: 'flex-start',
      backgroundColor: palette.surface,
      flexDirection: 'row',
      gap: spacing.lg,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.md,
    },
    first: { borderTopLeftRadius: LIST_RADIUS, borderTopRightRadius: LIST_RADIUS },
    last: { borderBottomLeftRadius: LIST_RADIUS, borderBottomRightRadius: LIST_RADIUS },
    pressed: { backgroundColor: palette.surfaceRaised },
    pressedSoft: { opacity: 0.75 },
    rule: {
      backgroundColor: palette.border,
      height: 1,
      left: spacing.xxl + spacing.xl,
      position: 'absolute',
      right: 0,
      top: 0,
    },
    dotWrap: { paddingTop: spacing.xs },
    body: { flex: 1, gap: spacing.xs, minWidth: 0 },
    headLine: { alignItems: 'center', flexDirection: 'row', gap: spacing.md },
    spacer: { flex: 1 },
    title: { color: palette.text, flexShrink: 1, fontSize: 15, fontWeight: '700', lineHeight: 20 },
    stateWord: { fontSize: 12.5, fontWeight: '700' },
    tagRow: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    tag: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.round,
      borderWidth: StyleSheet.hairlineWidth,
      flexShrink: 1,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.xs,
    },
    tagText: { color: palette.textMuted, fontSize: 11.5, fontWeight: '600' },
    line: { color: palette.textMuted, fontSize: 12.5, lineHeight: 18 },
    meterRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.md, marginTop: spacing.xs },
    meterTrack: {
      backgroundColor: palette.track,
      borderRadius: radius.round,
      flex: 1,
      height: 5,
      overflow: 'hidden',
    },
    meterFill: { height: '100%' },
    longChip: {
      alignItems: 'center',
      alignSelf: 'flex-start',
      backgroundColor: palette.waitSoft,
      borderColor: palette.wait,
      borderRadius: radius.round,
      borderWidth: StyleSheet.hairlineWidth,
      flexDirection: 'row',
      gap: spacing.sm,
      marginTop: spacing.xs,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.xs,
    },
    longChipText: { color: palette.warning, fontSize: 11.5, fontWeight: '700' },
    roundCard: {
      backgroundColor: palette.surface,
      borderColor: palette.border,
      borderRadius: LIST_RADIUS,
      borderWidth: StyleSheet.hairlineWidth,
      overflow: 'hidden',
    },
    roundCardRunning: { borderColor: palette.accent },
    roundHead: {
      alignItems: 'center',
      flexDirection: 'row',
      gap: spacing.md,
      paddingHorizontal: spacing.lg,
      paddingVertical: spacing.lg,
    },
    roundName: { color: palette.text, fontSize: 14, fontWeight: '700' },
    roundKind: { color: palette.textMuted, fontSize: 12.5, fontWeight: '600' },
    roundSubMeta: {
      alignItems: 'center',
      flexDirection: 'row',
      flexWrap: 'wrap',
      gap: spacing.sm,
      paddingBottom: spacing.sm,
      paddingHorizontal: spacing.lg,
    },
    inlineDiffBarWrap: { width: 42 },
    roundSummaryWrap: {
      gap: spacing.sm,
      paddingBottom: spacing.lg,
      paddingHorizontal: spacing.lg,
    },
    chipWrap: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    pill: {
      borderRadius: radius.round,
      paddingHorizontal: spacing.md,
      paddingVertical: spacing.xs,
    },
    pillText: { fontSize: 11.5, fontWeight: '700' },
    metaText: { color: palette.textFaint, fontSize: 12 },
    monoMeta: { ...monoText, color: palette.textMuted, fontSize: 11.5 },
    roundBody: {
      borderTopColor: palette.border,
      borderTopWidth: StyleSheet.hairlineWidth,
      gap: spacing.lg,
      padding: spacing.lg,
    },
    processDivider: {
      borderTopColor: palette.border,
      borderTopWidth: StyleSheet.hairlineWidth,
      gap: spacing.lg,
      paddingTop: spacing.lg,
    },
    roundSection: { gap: spacing.sm },
    sectionLabel: { color: palette.textFaint, fontSize: 11.5, fontWeight: '700', letterSpacing: 0.3 },
    bodyText: { color: palette.text, fontSize: 13.5, lineHeight: 19 },
    answerCut: { maxHeight: 220, overflow: 'hidden' },
    linkText: { color: palette.accent, fontSize: 12.5, fontWeight: '600' },
    askedBox: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      color: palette.textMuted,
      fontSize: 12.5,
      lineHeight: 18,
      padding: spacing.md,
    },
    inlineRow: { alignItems: 'center', flexDirection: 'row', flexWrap: 'wrap', gap: spacing.sm },
    listGap: { gap: spacing.sm },
    stepRow: { alignItems: 'flex-start', flexDirection: 'row', gap: spacing.sm },
    stepMark: { fontSize: 13, fontWeight: '700', width: 16 },
    stepText: { color: palette.text, flex: 1, fontSize: 13, lineHeight: 18 },
    saidRow: { alignItems: 'flex-start', flexDirection: 'row', gap: spacing.sm },
    saidText: { color: palette.textMuted, flex: 1, fontSize: 12.5, lineHeight: 18 },
    checkRow: { alignItems: 'flex-start', flexDirection: 'row', gap: spacing.sm },
    checkBody: { flex: 1, gap: spacing.xs },
    checkName: { color: palette.text, fontSize: 13, fontWeight: '600' },
    fileRow: { alignItems: 'center', flexDirection: 'row', gap: spacing.sm },
    fileStatus: { ...monoText, fontSize: 11.5, fontWeight: '700', width: 14 },
    filePath: { ...monoText, flex: 1, fontSize: 11.5 },
    fileDir: { color: palette.textFaint },
    fileName: { color: palette.text, fontWeight: '600' },
    judgementCard: {
      backgroundColor: palette.surfaceRaised,
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.sm,
      padding: spacing.md,
    },
    band: {
      borderColor: palette.border,
      borderRadius: radius.md,
      borderWidth: StyleSheet.hairlineWidth,
      gap: spacing.sm,
      marginHorizontal: spacing.xl,
      marginTop: spacing.md,
      paddingHorizontal: spacing.xl,
      paddingVertical: spacing.lg,
    },
    bandHead: { alignItems: 'center', flexDirection: 'row', gap: spacing.sm },
    bandLabel: { color: palette.textMuted, fontSize: 12, fontWeight: '700' },
    bandTitle: { color: palette.text, flex: 1, fontSize: 13.5, fontWeight: '700' },
    bandDetail: { color: palette.textMuted, flexShrink: 1, fontSize: 12 },
    bandActions: { flexDirection: 'row', flexWrap: 'wrap', gap: spacing.md, marginTop: spacing.xs },
    banner: {
      alignItems: 'center',
      borderRadius: radius.md,
      flexDirection: 'row',
      gap: spacing.lg,
      paddingHorizontal: spacing.xl,
      paddingVertical: spacing.lg,
    },
    bannerText: { color: palette.text, flex: 1, fontSize: 13.5, fontWeight: '600', lineHeight: 19 },
  });
