// Pure report model, aggregation, filtering, and safe Markdown export for the mobile loop screen.
// Mirrors native/windows/web/src/loops/report.ts so desktop and mobile present identical metrics,
// headlines, net file counts, turn filters, and clipboard exports.
import type { MobileLoop, MobileLoopImprovement, MobileLoopJudgement, MobileLoopRounds } from '@/api/types';
import {
  answerLine,
  criterionDetail,
  criterionTitle,
  drivenMinutes,
  formatDurationMs,
  formatMinutes,
  formatUsd,
  guardFlagWords,
  hasGuardFlags,
  improveEndWords,
  improvementChip,
  iterationProgress,
  judgeName,
  improvementKey,
  improvementName,
  loopReview,
  loopTurns,
  pauseReasonWords,
  roundOf,
  sanitizeDisplayText,
  stateChip,
  stopReasonWords,
  verdictChip,
  type LoopReview,
  type LoopTurn,
} from '@/lib/loops';
import type { Tone } from '@/lib/status-tone';

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

export type TurnFilter = 'all' | 'issues' | 'improvements';

export interface AggregatedFile {
  path: string;
  oldPath?: string;
  status: string;
  added?: number;
  removed?: number;
  turnKeys: string[];
  latestRunId?: string | null;
}

export interface MobileCriteriaSummary {
  passed: number;
  failed: number;
  pending: number;
  total: number;
  passRate: number;
  needsNewTest: boolean;
  newTestAdded: boolean;
  newTestCount: number;
}

export interface MobileChangesSummary {
  files: number;
  added: number;
  removed: number;
  uniqueFiles: AggregatedFile[];
  extraUnlisted: number;
  fromRounds: boolean;
}

export interface MobileGuardSummary {
  available: boolean;
  unavailableReason?: string | null;
  clean: boolean;
  flagCount: number;
  protectedFiles: number;
  testsAtStart: number;
  testsNow: number;
  testsDelta: number;
  skipsAdded: number;
  hasTestCounts: boolean;
}

export interface MobileLoopConclusion {
  turn: LoopTurn;
  answer: string;
}

export interface KeptImprovementNote {
  turn: LoopTurn;
  lens: string;
  /** MC-573: the accepted proposal it carried out. */
  proposal?: string;
  round: number;
  summary: string;
}

export interface MobileImproveSummary {
  total: number;
  kept: number;
  reverted: number;
  nothing: number;
  running: number;
  unfinished: number;
  items: MobileLoopImprovement[];
  keptNotes: KeptImprovementNote[];
}

export interface MobileLoopReport {
  tone: Tone;
  headlineKey: string;
  review: LoopReview | null;
  criteria: MobileCriteriaSummary;
  changes: MobileChangesSummary;
  guard: MobileGuardSummary;
  conclusion: MobileLoopConclusion | null;
  latestJudgement: { judgement: MobileLoopJudgement; totalCount: number } | null;
  improvements: MobileImproveSummary;
  turns: LoopTurn[];
  looseJudgements: MobileLoopJudgement[];
  issueTurnCount: number;
  improvementTurnCount: number;
  flakyCriteriaIds: Set<string>;
}

export function isKeptTurn(turn: LoopTurn): boolean {
  if (turn.kind === 'iteration') return true;
  return turn.it.outcome === 'kept';
}

export function isIssueTurn(turn: LoopTurn): boolean {
  if (turn.judgements.some((j) => j.verdict === 'notMet' || j.verdict === 'unavailable')) return true;
  if (turn.kind === 'improvement') {
    return (
      turn.it.outcome === 'reverted' ||
      turn.it.outcome === 'unfinished' ||
      (turn.it.failed?.length ?? 0) > 0 ||
      (turn.it.flags?.length ?? 0) > 0
    );
  }
  return (
    turn.it.outcome === 'failed' ||
    turn.it.outcome === 'stopped' ||
    (turn.it.failed?.length ?? 0) > 0 ||
    (turn.it.flaky?.length ?? 0) > 0
  );
}

export function filterTurns(turns: readonly LoopTurn[], filter: TurnFilter): LoopTurn[] {
  if (filter === 'issues') return turns.filter(isIssueTurn);
  if (filter === 'improvements') return turns.filter((turn) => turn.kind === 'improvement');
  return [...turns];
}

export function splitFilePath(filePath: string): { dir: string; name: string } {
  const normalized = filePath.replace(/\\/g, '/');
  const slash = normalized.lastIndexOf('/');
  if (slash < 0) return { dir: '', name: filePath };
  return { dir: normalized.slice(0, slash + 1), name: normalized.slice(slash + 1) };
}

export function diffShare(added: number, removed: number): { addPct: number; delPct: number } {
  const a = Number.isFinite(added) && added > 0 ? added : 0;
  const r = Number.isFinite(removed) && removed > 0 ? removed : 0;
  const total = a + r;
  if (total === 0) return { addPct: 0, delPct: 0 };
  const addPct = Math.round((a / total) * 100);
  return { addPct, delPct: 100 - addPct };
}

export function isLongGoal(goal: string): boolean {
  const trimmed = goal.trim();
  return trimmed.length > 240 || trimmed.split('\n').length > 3;
}

export function formatSignedDelta(delta: number): string {
  if (!Number.isFinite(delta) || delta === 0) return '0';
  if (delta > 0) return `+${delta}`;
  return `−${Math.abs(delta)}`;
}

export function reportHeadlineKey(
  loop: Pick<MobileLoop, 'state'> & Partial<Pick<MobileLoop, 'stopReason' | 'criteria' | 'judgements'>>,
  review: LoopReview | null,
): string {
  if (loop.state === 'passed') {
    if (review === 'open') return 'loop.ui.report.headline.passedReview';
    if (review === 'merged') return 'loop.ui.report.headline.passedMerged';
    return 'loop.ui.report.headline.passed';
  }
  if (loop.state === 'failed') {
    if (loop.stopReason === 'prepareFailed') return 'loop.ui.report.headline.failedPrepare';
    if (loop.stopReason === 'criterionUnrunnable') return 'loop.ui.report.headline.failedUnrunnable';
    const criteria = loop.criteria ?? [];
    const allCriteriaPassed = criteria.length > 0 && criteria.every((c) => c.status === 'passed');
    if (allCriteriaPassed) {
      const judgements = loop.judgements ?? [];
      if (judgements[judgements.length - 1]?.verdict === 'notMet') {
        return 'loop.ui.report.headline.failedJudge';
      }
      return 'loop.ui.report.headline.failedUnmet';
    }
    return 'loop.ui.report.headline.failed';
  }
  if (loop.state === 'stopped') return 'loop.ui.report.headline.stopped';
  if (loop.state === 'paused') return 'loop.ui.report.headline.paused';
  return 'loop.ui.report.headline.running';
}

function sumOptional(a: number | undefined, b: number | undefined): number | undefined {
  if (a === undefined && b === undefined) return undefined;
  return (a ?? 0) + (b ?? 0);
}

/** Deduplicates net changed files across kept turns in chronological order, matching desktop `aggregateChangedFiles`. */
export function aggregateChangedFiles(
  turns: readonly LoopTurn[],
  rounds: MobileLoopRounds | null,
): MobileChangesSummary {
  const kept = turns.filter(isKeptTurn);
  const byPath = new Map<string, AggregatedFile>();
  let extraUnlisted = 0;
  let sawRoundFiles = false;

  for (const turn of kept) {
    const round = roundOf(rounds, turn);
    if (!round || (round.files.length === 0 && round.more === 0)) continue;
    sawRoundFiles = true;
    extraUnlisted += Math.max(0, round.more);

    for (const file of round.files) {
      const earlier = (file.oldPath ? byPath.get(file.oldPath) : undefined) ?? byPath.get(file.path);
      if (file.oldPath && byPath.has(file.oldPath)) byPath.delete(file.oldPath);
      byPath.delete(file.path);

      if (earlier?.status === 'A' && file.status === 'D') continue;

      let status = file.status;
      if (earlier?.status === 'A') status = 'A';
      else if (earlier?.status === 'D' && file.status === 'A') status = 'M';
      else if (earlier?.status === 'R' && file.status === 'M') status = 'R';

      const oldPath = earlier?.status === 'A' ? undefined : (earlier?.oldPath ?? file.oldPath);
      const added = sumOptional(earlier?.added, file.added);
      const removed = sumOptional(earlier?.removed, file.removed);

      let path = file.path;
      let nextOldPath = oldPath;
      if (oldPath && status === 'D') {
        path = oldPath;
        nextOldPath = undefined;
      } else if (oldPath && oldPath === file.path) {
        if ((added ?? 0) + (removed ?? 0) === 0) continue;
        path = oldPath;
        nextOldPath = undefined;
        status = 'M';
      }

      const turnKeys = earlier
        ? earlier.turnKeys.includes(turn.key)
          ? earlier.turnKeys
          : [...earlier.turnKeys, turn.key]
        : [turn.key];

      const entry: AggregatedFile = {
        path,
        status,
        turnKeys,
        latestRunId: turn.runId ?? earlier?.latestRunId ?? null,
      };
      if (nextOldPath !== undefined) entry.oldPath = nextOldPath;
      if (added !== undefined) entry.added = added;
      if (removed !== undefined) entry.removed = removed;
      byPath.set(path, entry);
    }
  }

  const uniqueFiles = [...byPath.values()].sort((a, b) => {
    const aChurn = (a.added ?? 0) + (a.removed ?? 0);
    const bChurn = (b.added ?? 0) + (b.removed ?? 0);
    if (bChurn !== aChurn) return bChurn - aChurn;
    return a.path.localeCompare(b.path);
  });

  if (sawRoundFiles) {
    const added = uniqueFiles.reduce((sum, f) => sum + (f.added ?? 0), 0);
    const removed = uniqueFiles.reduce((sum, f) => sum + (f.removed ?? 0), 0);
    return {
      files: uniqueFiles.length + extraUnlisted,
      added,
      removed,
      uniqueFiles,
      extraUnlisted,
      fromRounds: true,
    };
  }

  const files = kept.reduce((sum, turn) => sum + Math.max(0, turn.it.changedFiles), 0);
  const added = kept.reduce((sum, turn) => sum + Math.max(0, turn.it.added), 0);
  const removed = kept.reduce((sum, turn) => sum + Math.max(0, turn.it.removed), 0);
  return { files, added, removed, uniqueFiles: [], extraUnlisted: 0, fromRounds: false };
}

export function latestKeptConclusion(
  turns: readonly LoopTurn[],
  rounds: MobileLoopRounds | null,
): MobileLoopConclusion | null {
  const newestFirst = [...turns].reverse();
  const findIn = (list: readonly LoopTurn[]): MobileLoopConclusion | null => {
    for (const turn of list) {
      const round = roundOf(rounds, turn);
      const answer = round?.answer.trim() ?? '';
      if (answer.length > 0) return { turn, answer };
    }
    return null;
  };
  return (
    findIn(newestFirst.filter((turn) => turn.kind === 'iteration')) ??
    findIn(newestFirst.filter((turn) => turn.kind === 'improvement' && turn.it.outcome === 'kept'))
  );
}

export function keptImprovementNotes(
  turns: readonly LoopTurn[],
  rounds: MobileLoopRounds | null,
): KeptImprovementNote[] {
  const notes: KeptImprovementNote[] = [];
  for (const turn of turns) {
    if (turn.kind !== 'improvement' || turn.it.outcome !== 'kept') continue;
    const round = roundOf(rounds, turn);
    const summary = answerLine(round?.answer ?? '');
    if (!summary) continue;
    notes.push({ turn, lens: turn.it.lens, round: turn.it.round, ...(turn.it.proposal ? { proposal: turn.it.proposal } : {}), summary });
  }
  return notes;
}

export function reportSteps(
  turns: readonly LoopTurn[],
  rounds: MobileLoopRounds | null,
): { turn: LoopTurn; index: number; summary: string }[] {
  return turns
    .map((turn, index) => ({ turn, index, summary: answerLine(roundOf(rounds, turn)?.answer ?? '') }))
    .filter(({ turn }) => isKeptTurn(turn));
}

export function buildMobileLoopReport(
  loop: MobileLoop,
  rounds: MobileLoopRounds | null,
  paneOpen: boolean,
): MobileLoopReport {
  const { turns, loose } = loopTurns(loop);
  const review = loopReview(loop, paneOpen);
  const tone: Tone =
    loop.state === 'passed'
      ? 'done'
      : loop.state === 'failed'
        ? 'err'
        : loop.state === 'stopped'
          ? 'stop'
          : loop.state === 'paused' || loop.pausing || hasGuardFlags(loop)
            ? 'wait'
            : 'run';

  const passed = loop.criteria.filter((c) => c.status === 'passed').length;
  const failed = loop.criteria.filter((c) => c.status === 'failed').length;
  const total = loop.criteria.length;
  const pending = Math.max(0, total - passed - failed);
  const guardAvailable = !loop.guard?.unavailable;
  const testsAtStart = loop.guard?.testsAtStart ?? 0;
  const testsNow = loop.guard?.testsNow ?? 0;
  const testsDelta = testsNow - testsAtStart;
  const newTestCount = Math.max(0, testsDelta);
  const needsNewTest = Boolean(loop.requireNewTest);
  const newTestAdded = needsNewTest && guardAvailable && testsDelta > 0;

  const criteria: MobileCriteriaSummary = {
    passed,
    failed,
    pending,
    total,
    passRate: total > 0 ? passed / total : 0,
    needsNewTest,
    newTestAdded,
    newTestCount,
  };

  const guardFlags = loop.guard?.flags ?? [];
  const touchedCount = loop.guard?.touched?.length ?? 0;
  const guard: MobileGuardSummary = {
    available: guardAvailable,
    unavailableReason: loop.guard?.unavailableReason ?? null,
    clean: guardAvailable && guardFlags.length === 0 && touchedCount === 0,
    flagCount: guardAvailable ? Math.max(guardFlags.length, touchedCount > 0 ? 1 : 0) : 0,
    protectedFiles: loop.guard?.protectedFiles ?? 0,
    testsAtStart,
    testsNow,
    testsDelta,
    skipsAdded: loop.guard?.skipsAdded ?? 0,
    hasTestCounts: guardAvailable && (testsAtStart > 0 || testsNow > 0),
  };

  const changes = aggregateChangedFiles(turns, rounds);
  const conclusion = latestKeptConclusion(turns, rounds);

  const judgements = loop.judgements ?? [];
  const latestJudgement =
    judgements.length > 0 ? { judgement: judgements[judgements.length - 1]!, totalCount: judgements.length } : null;

  const items = loop.improvements ?? [];
  const improvements: MobileImproveSummary = {
    total: items.length,
    kept: items.filter((i) => i.outcome === 'kept').length,
    reverted: items.filter((i) => i.outcome === 'reverted').length,
    nothing: items.filter((i) => i.outcome === 'nothing').length,
    running: items.filter((i) => i.outcome === 'running').length,
    unfinished: items.filter((i) => i.outcome === 'unfinished').length,
    items,
    keptNotes: keptImprovementNotes(turns, rounds),
  };

  const flakyCriteriaIds = new Set<string>();
  const reversedIters = [...loop.iterations].reverse();
  const latestCheckedIter = reversedIters.find((it) => it.outcome !== 'running') ?? reversedIters[0];
  for (const id of latestCheckedIter?.flaky ?? []) flakyCriteriaIds.add(id);

  return {
    tone,
    headlineKey: reportHeadlineKey(loop, review),
    review,
    criteria,
    changes,
    guard,
    conclusion,
    latestJudgement,
    improvements,
    turns,
    looseJudgements: loose,
    issueTurnCount: turns.filter(isIssueTurn).length,
    improvementTurnCount: turns.filter((turn) => turn.kind === 'improvement').length,
    flakyCriteriaIds,
  };
}

// ── Safe Markdown export (parity with desktop formatLoopReportMarkdown) ──────

function markdownInlineText(text: string): string {
  const oneLine = sanitizeDisplayText(text).replace(/[\r\n]+/g, ' ').trim();
  return oneLine.replace(/\\+([[\]<>`]?)|[[\]<>`]/g, (match, special: string | undefined) => {
    if (special === undefined) return `\\${match}`;
    if (special === '') return match;
    const slashes = match.slice(0, -1);
    return `${slashes}${slashes}\\${special}`;
  });
}

function markdownCodeSpan(text: string, max = 1000): string {
  let one = sanitizeDisplayText(text).replace(/\s+/g, (ws) => (ws.includes('\n') || ws.includes('\r') ? ' ⏎ ' : ws));
  if (one.length === 0) return '';
  if (one.length > max) one = `${one.slice(0, max)}…`;
  let longest = 0;
  for (const run of one.match(/`+/g) ?? []) {
    if (run.length > longest) longest = run.length;
  }
  const fence = '`'.repeat(longest + 1);
  const needsPad =
    one.startsWith('`') || one.endsWith('`') || (one.startsWith(' ') && one.endsWith(' ') && one.trim().length > 0);
  const pad = needsPad ? ' ' : '';
  return `${fence}${pad}${one}${pad}${fence}`;
}

function closeUnclosedFence(text: string): string {
  let openChar: '`' | '~' | null = null;
  let openLen = 0;
  for (const line of text.split('\n')) {
    if (openChar === null) {
      const m = /^ {0,3}(`{3,}|~{3,})(.*)$/.exec(line);
      if (m) {
        const fence = m[1]!;
        const info = m[2] ?? '';
        if (fence[0] === '~' || !info.includes('`')) {
          openChar = fence[0] as '`' | '~';
          openLen = fence.length;
        }
      }
    } else {
      const closeRe = openChar === '`' ? /^ {0,3}(`{3,})[ \t]*$/ : /^ {0,3}(~{3,})[ \t]*$/;
      const m = closeRe.exec(line);
      if (m && m[1]!.length >= openLen) {
        openChar = null;
        openLen = 0;
      }
    }
  }
  return openChar ? `${text}\n${openChar.repeat(openLen)}` : text;
}

function escapeClosableHtmlBlocks(text: string): string {
  let openChar: '`' | '~' | null = null;
  let openLen = 0;
  return text
    .split('\n')
    .map((line) => {
      if (openChar === null) {
        const m = /^ {0,3}(`{3,}|~{3,})(.*)$/.exec(line);
        if (m) {
          const fence = m[1]!;
          const info = m[2] ?? '';
          if (fence[0] === '~' || !info.includes('`')) {
            openChar = fence[0] as '`' | '~';
            openLen = fence.length;
            return line;
          }
        }
        return line.replace(/^( {0,3})<(?=!--|\?|![A-Za-z]|!\[CDATA\[|(?:pre|script|style|textarea)(?:[\s>]|$))/i, '$1\\<');
      }
      const closeRe = openChar === '`' ? /^ {0,3}(`{3,})[ \t]*$/ : /^ {0,3}(~{3,})[ \t]*$/;
      const closeMatch = closeRe.exec(line);
      if (closeMatch && closeMatch[1]!.length >= openLen) {
        openChar = null;
        openLen = 0;
      }
      return line;
    })
    .join('\n');
}

function truncateMarkdownExcerpt(text: string, max = 1500): string {
  const clean = escapeClosableHtmlBlocks(sanitizeDisplayText(text).replace(/\r\n?/g, '\n'));
  if (clean.length <= max) return closeUnclosedFence(clean);
  const sliced = clean.slice(0, max).trimEnd();
  return `${closeUnclosedFence(sliced)}\n…`;
}

export function formatMobileLoopReportMarkdown(
  loop: MobileLoop,
  rounds: MobileLoopRounds | null,
  t: Translate,
  options: { now?: number; paneOpen?: boolean; branch?: string | null } = {},
): string {
  const now = options.now ?? Date.now();
  const report = buildMobileLoopReport(loop, rounds, options.paneOpen ?? Boolean(loop.paneOpen));
  const chip = stateChip(loop, t);
  const { current, max } = iterationProgress(loop);
  const elapsed = formatMinutes(drivenMinutes(loop, now), t);
  const rawReason = pauseReasonWords(loop, t) || stopReasonWords(loop.stopReason, t);
  const reason = rawReason ? markdownInlineText(rawReason) : '';

  const lines: string[] = [];
  lines.push(`# ${markdownInlineText(loop.title)}`);
  lines.push('');
  lines.push(`**${chip.label}** — ${t(report.headlineKey)}${reason ? ` (${reason})` : ''}`);
  lines.push('');

  const cleanGoal = closeUnclosedFence(escapeClosableHtmlBlocks(sanitizeDisplayText(loop.goal).replace(/\r\n?/g, '\n').trim()));
  if (cleanGoal.length > 0) {
    lines.push(`## ${t('loop.ui.report.goalLabel')}`);
    for (const line of cleanGoal.split('\n')) {
      lines.push(`> ${line}`);
    }
    lines.push('');
  }

  const metricRows: string[] = [
    `- **${t('loop.ui.report.metric.criteria')}**: ${t('loop.ui.report.metric.criteriaPassed', { passed: report.criteria.passed, total: report.criteria.total })}`,
    `- **${t('loop.ui.stat.iterations')}**: ${current} / ${max}`,
    `- **${t('loop.ui.stat.elapsed')}**: ${elapsed}`,
    `- **${t('loop.ui.stat.cost')}**: ${formatUsd(loop.costUsd)}`,
  ];
  if (report.changes.files > 0) {
    metricRows.push(
      `- **${t('loop.ui.report.metric.changes')}**: ${t('loop.ui.report.metric.filesCount', { count: report.changes.files })} (+${report.changes.added} / -${report.changes.removed})`,
    );
  } else {
    metricRows.push(`- **${t('loop.ui.report.metric.changes')}**: ${t('loop.ui.report.metric.noChanges')}`);
  }
  if (loop.mergedCommit) {
    const mergedBase = loop.mergedBaseBranch ? ` (${markdownCodeSpan(loop.mergedBaseBranch)})` : '';
    metricRows.push(`- **${t('loop.ui.state.merged')}**: ${markdownCodeSpan(loop.mergedCommit.slice(0, 8))}${mergedBase}`);
  }
  const testsDeltaLabel = report.guard.hasTestCounts
    ? t('loop.ui.report.metric.testsDelta', {
        start: report.guard.testsAtStart,
        now: report.guard.testsNow,
        delta: formatSignedDelta(report.guard.testsDelta),
      })
    : '';
  if (!report.guard.available) {
    const guardLabel = t(report.guard.unavailableReason === 'noGit' ? 'loop.ui.guard.unavailableNoGit' : 'loop.ui.guard.unavailable');
    metricRows.push(`- **${t('loop.ui.stat.guard')}**: ${guardLabel}`);
  } else if (report.guard.flagCount > 0) {
    const flagLabel = t('loop.ui.guard.flagCount', { count: report.guard.flagCount });
    metricRows.push(`- **${t('loop.ui.stat.guard')}**: ${flagLabel}${testsDeltaLabel ? ` (${testsDeltaLabel})` : ''}`);
  } else {
    metricRows.push(`- **${t('loop.ui.stat.guard')}**: ${testsDeltaLabel || t('loop.ui.guard.clean')}`);
  }
  const safeBranch = (options.branch ?? loop.branch) ? markdownCodeSpan((options.branch ?? loop.branch)!) : '';
  if (safeBranch) metricRows.push(`- ${t('loop.ui.detail.branch', { branch: safeBranch })}`);
  const safeSha = loop.baseCommit ? markdownCodeSpan(loop.baseCommit.slice(0, 7)) : '';
  if (safeSha) metricRows.push(`- ${t('loop.ui.detail.baseCommit', { sha: safeSha })}`);
  lines.push(...metricRows, '');

  if (loop.criteria.length > 0) {
    lines.push(`## ${t('loop.ui.report.criteriaTitle')}`);
    for (const c of loop.criteria) {
      const box = c.status === 'passed' ? '[x]' : '[ ]';
      const detail = markdownCodeSpan(criterionDetail(c, t));
      const summary = c.evidence?.summary ? markdownInlineText(c.evidence.summary) : '';
      const ev = summary ? ` — ${summary}` : '';
      const dur = formatDurationMs(c.evidence?.durationMs);
      const tail = [detail, dur ? `(${dur})` : ''].filter(Boolean).join(' ');
      lines.push(`- ${box} ${markdownInlineText(criterionTitle(c))}${ev}${tail ? ` ${tail}` : ''}`);
    }
    lines.push('');
  }

  const guardFlags = loop.guard?.flags ?? [];
  const guardTouched = loop.guard?.touched ?? [];
  if (report.guard.available && (guardFlags.length > 0 || guardTouched.length > 0 || report.guard.skipsAdded > 0)) {
    lines.push(`## ${t('loop.ui.guard.title')}`);
    for (const flag of guardFlags) lines.push(`- ${markdownInlineText(guardFlagWords(flag, t))}`);
    if (report.guard.skipsAdded > 0) lines.push(`- ${t('loop.ui.guard.skips', { count: report.guard.skipsAdded })}`);
    if (guardTouched.length > 0) {
      const files = guardTouched.map((file) => markdownCodeSpan(file) || '`?`').join(', ');
      lines.push(`- ${t('loop.ui.guard.touched')}: ${files}`);
    }
    lines.push('');
  }

  if (report.latestJudgement) {
    const j = report.latestJudgement.judgement;
    const verdict = verdictChip(j, t);
    const who = [judgeName(j.agent), j.model].filter(Boolean).map((s) => markdownInlineText(String(s))).filter(Boolean).join(' · ');
    lines.push(`## ${t('loop.ui.judge.title')}`);
    lines.push(`- **${verdict.label}**${who ? ` (${who})` : ''}`);
    const reasonText = sanitizeDisplayText(j.reason).replace(/\r\n?/g, '\n').trim();
    if (reasonText) {
      const reasonLines = reasonText.split('\n');
      if (reasonLines.length === 1) lines.push(`- ${markdownInlineText(reasonLines[0]!)}`);
      else for (const line of reasonLines) lines.push(`> ${markdownInlineText(line)}`);
    }
    lines.push('');
  }

  if (report.improvements.total > 0) {
    const noteByKey = new Map(report.improvements.keptNotes.map((n) => [n.turn.key, n.summary]));
    lines.push(`## ${t('loop.ui.improve.title')}`);
    for (const item of report.improvements.items) {
      const itemChip = improvementChip(item, t);
      const diff = item.changedFiles > 0 ? ` (${t('loop.ui.iteration.changedFiles', { count: item.changedFiles })}, +${item.added}/-${item.removed})` : '';
      const flags = (item.flags ?? []).length > 0 ? ` [${(item.flags ?? []).map((f) => markdownInlineText(guardFlagWords(f, t))).join(', ')}]` : '';
      const rawNote = noteByKey.get(improvementKey(item));
      const note = rawNote ? markdownInlineText(rawNote) : '';
      lines.push(`- ${markdownInlineText(improvementName(loop, item, t))} (${t('loop.ui.improve.round', { n: item.round })}): **${itemChip.label}**${diff}${flags}${note ? ` — ${note}` : ''}`);
    }
    if (loop.improveEnd) lines.push(`- ${markdownInlineText(improveEndWords(loop.improveEnd, t))}`);
    lines.push('');
  }

  if (report.conclusion) {
    lines.push(`## ${t('loop.ui.report.conclusionTitle')}`);
    lines.push(truncateMarkdownExcerpt(report.conclusion.answer, 1500));
    lines.push('');
  }

  if (report.changes.uniqueFiles.length > 0) {
    lines.push(`## ${t('loop.ui.report.filesTitle')}`);
    const shown = report.changes.uniqueFiles.slice(0, 30);
    for (const file of shown) {
      const pathText = file.status === 'R' && file.oldPath ? `${file.oldPath} → ${file.path}` : file.path;
      const safeStatus = markdownCodeSpan(file.status) || '`?`';
      const safePath = markdownCodeSpan(pathText) || '`?`';
      const counts = file.added !== undefined || file.removed !== undefined ? ` (+${file.added ?? 0}/-${file.removed ?? 0})` : '';
      lines.push(`- ${safeStatus} ${safePath}${counts}`);
    }
    const remaining = report.changes.uniqueFiles.length - shown.length + report.changes.extraUnlisted;
    if (remaining > 0) lines.push(`- ${t('loop.ui.round.filesNotListed', { count: remaining })}`);
    lines.push('');
  }

  if ((loop.agentNotes?.length ?? 0) > 0) {
    lines.push(`## ${t('loop.ui.notes.title')}`);
    for (const note of loop.agentNotes ?? []) {
      lines.push(`- **${markdownInlineText(note.from)}**: ${markdownInlineText(note.text)}`);
    }
    lines.push('');
  }

  if (!report.conclusion && report.turns.length > 0) {
    lines.push(`## ${t('loop.ui.report.timelineTitle')}`);
    for (const turn of report.turns) {
      const round = roundOf(rounds, turn);
      const summary = markdownInlineText(answerLine(round?.answer ?? ''));
      const title =
        turn.kind === 'improvement'
          ? `${markdownInlineText(improvementName(loop, turn.it, t))} (${t('loop.ui.improve.round', { n: turn.it.round })})`
          : t('loop.ui.iterationNumber', { n: turn.it.n });
      const status = markdownInlineText(turn.kind === 'improvement' ? improvementChip(turn.it, t).label : turn.it.outcome);
      lines.push(`- ${title} · ${status}${summary ? ` — ${summary}` : ''}`);
    }
    lines.push('');
  }

  return `${lines.join('\n').trimEnd()}\n`;
}
