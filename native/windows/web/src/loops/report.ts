// Pure report model, aggregation, filtering, and Markdown export for the loop result report (LoopDetail).
import type { Translate } from '../i18n/locale';
import {
  criterionDetail, criterionTitle, drivenMinutes, formatDurationMs, formatMinutes, formatUsd,
  guardFlagWords, hasGuardFlags, improveEndWords, improvementChip, improvementKey, improvementName, iterationProgress, judgeName,
  loopReview, noJudgement, pauseReasonWords, stateChip, stopReasonWords, verdictChip,
  type LoopReview, type LoopTone,
} from './model';
import { answerLine, loopTurns, roundOf, type LoopRound, type LoopRoundsAnswer, type LoopTurn } from './rounds';
import type { CriterionLevel, LoopImprovement, LoopJudgement, LoopRecord } from './types';

export type TurnFilter = 'all' | 'issues' | 'improvements';

export type FileDiffSpan = 'full' | 'latestOnly' | 'none';

export interface AggregatedFile {
  path: string;
  oldPath?: string;
  status: string;
  added?: number;
  removed?: number;
  turnKeys: string[];
  /**
   * Snapshot pair passed to `StepDiff`:
   * - `diffSpan === 'full'`: earliest kept touching turn's `base` to latest kept touching turn's `tree`
   *   (cumulative net diff across all kept turns that edited the file).
   * - `diffSpan === 'latestOnly'`: earlier turn lacked snapshots, so only the latest touching turn's pair is available.
   * - `diffSpan === 'none'`: latest touching turn lacked snapshots, so diff cannot be shown.
   */
  base?: string;
  tree?: string;
  diffSpan: FileDiffSpan;
}

export interface LoopCriteriaSummary {
  passed: number;
  failed: number;
  pending: number;
  total: number;
  passRate: number;
  needsNewTest: boolean;
  newTestAdded: boolean;
  newTestCount: number;
}

export interface LoopChangesSummary {
  files: number;
  added: number;
  removed: number;
  uniqueFiles: AggregatedFile[];
  extraUnlisted: number;
  fromRounds: boolean;
}

export interface LoopGuardSummary {
  available: boolean;
  unavailableReason?: string;
  clean: boolean;
  flagCount: number;
  protectedFiles: number;
  testsAtStart: number;
  testsNow: number;
  testsDelta: number;
  skipsAdded: number;
  hasTestCounts: boolean;
}

export interface LoopConclusion {
  turn: LoopTurn;
  answer: string;
}

export interface KeptImprovementNote {
  turn: LoopTurn;
  lens: string;
  round: number;
  summary: string;
}

export interface LoopImproveSummary {
  total: number;
  kept: number;
  reverted: number;
  nothing: number;
  running: number;
  unfinished: number;
  items: LoopImprovement[];
  keptNotes: KeptImprovementNote[];
}

export interface LoopReportSummary {
  tone: LoopTone;
  headlineKey: string;
  review: LoopReview | null;
  criteria: LoopCriteriaSummary;
  changes: LoopChangesSummary;
  guard: LoopGuardSummary;
  conclusion: LoopConclusion | null;
  latestJudgement: { judgement: LoopJudgement; totalCount: number } | null;
  /** v0.7.1 (L5): highest evidence ladder rung reached across passed deciding criteria and independent verification. */
  reachedLevel: CriterionLevel | null;
  /** v0.7.1 (L5): true when every deciding criterion passed and the latest independent judgement returned `met`. */
  l5Verified: boolean;
  improvements: LoopImproveSummary;
  turns: LoopTurn[];
  looseJudgements: LoopJudgement[];
  issueTurnCount: number;
  improvementTurnCount: number;
  flakyCriteriaIds: Set<string>;
}

/**
 * Whether a turn's edits are confirmed kept in the worktree:
 * iterations stay on the branch; improvements only stay when `outcome === 'kept'`
 * (`reverted`, `nothing`, `unfinished`, and in-flight `running` improvements are excluded).
 */
export function isKeptTurn(turn: LoopTurn): boolean {
  if (turn.kind === 'iteration') return true;
  return turn.it.outcome === 'kept';
}

/** Whether a turn had a failure, guard flag, flaky check, revert, or judge refusal/error. */
export function isIssueTurn(turn: LoopTurn): boolean {
  if (turn.judgements.some((j) => j.verdict === 'notMet' || noJudgement(j.verdict))) return true;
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

/** Filters turns according to the timeline toolbar selection. */
export function filterTurns(turns: readonly LoopTurn[], filter: TurnFilter): LoopTurn[] {
  if (filter === 'issues') return turns.filter(isIssueTurn);
  if (filter === 'improvements') return turns.filter((turn) => turn.kind === 'improvement');
  return [...turns];
}

/** Splits a file path into its muted directory prefix and highlighted file name. */
export function splitFilePath(filePath: string): { dir: string; name: string } {
  const normalized = filePath.replace(/\\/g, '/');
  const slash = normalized.lastIndexOf('/');
  if (slash < 0) return { dir: '', name: filePath };
  return { dir: normalized.slice(0, slash + 1), name: normalized.slice(slash + 1) };
}

/** Proportional bar shares (`0–100`) for added vs removed line counts. */
export function diffShare(added: number, removed: number): { addPct: number; delPct: number } {
  const a = Number.isFinite(added) && added > 0 ? added : 0;
  const r = Number.isFinite(removed) && removed > 0 ? removed : 0;
  const total = a + r;
  if (total === 0) return { addPct: 0, delPct: 0 };
  const addPct = Math.round((a / total) * 100);
  return { addPct, delPct: 100 - addPct };
}

/** Whether a goal text is long enough to start clamped with a show-more toggle. */
export function isLongGoal(goal: string): boolean {
  const trimmed = goal.trim();
  return trimmed.length > 240 || trimmed.split('\n').length > 3;
}

/**
 * Picks the verdict headline locale key matching the loop's state, stop reason, criteria status,
 * and review status — ensuring a failure headline never contradicts all-passed criteria or setup errors.
 */
export function reportHeadlineKey(
  loop: Pick<LoopRecord, 'state'> & Partial<Pick<LoopRecord, 'stopReason' | 'criteria' | 'judgements'>>,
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

/** Aggregates unique changed files across kept turns in chronological order, keeping cumulative `firstBase → lastTree` snapshots. */
export function aggregateChangedFiles(
  turns: readonly LoopTurn[],
  rounds: LoopRoundsAnswer | null,
): LoopChangesSummary {
  const kept = turns.filter(isKeptTurn);
  const byPath = new Map<string, AggregatedFile>();
  let extraUnlisted = 0;
  let sawRoundFiles = false;

  for (const turn of kept) {
    const round = roundOf(rounds, turn);
    if (!round || (round.files.length === 0 && round.more === 0)) continue;
    sawRoundFiles = true;
    extraUnlisted += Math.max(0, round.more);
    const hasSnapshot = Boolean(round.base && round.tree);

    for (const file of round.files) {
      const earlier = (file.oldPath ? byPath.get(file.oldPath) : undefined) ?? byPath.get(file.path);
      if (file.oldPath && byPath.has(file.oldPath)) byPath.delete(file.oldPath);
      byPath.delete(file.path);

      if (earlier?.status === 'A' && file.status === 'D') {
        // Added then deleted in kept turns: net no change.
        continue;
      }

      let status = file.status;
      if (earlier?.status === 'A') status = 'A';
      else if (earlier?.status === 'D' && file.status === 'A') status = 'M';
      else if (earlier?.status === 'R' && file.status === 'M') status = 'R';

      const oldPath = earlier?.status === 'A' ? undefined : earlier?.oldPath ?? file.oldPath;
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
        ? (earlier.turnKeys.includes(turn.key) ? earlier.turnKeys : [...earlier.turnKeys, turn.key])
        : [turn.key];

      // Preserve the earliest kept touching turn's `base` and advance `tree` to the latest kept touching turn
      // so `mightyCheckpointDiff(base, tree, path, oldPath)` returns the true cumulative net diff across turns.
      let base: string | undefined;
      let tree: string | undefined;
      let diffSpan: FileDiffSpan;
      if (!hasSnapshot) {
        base = undefined;
        tree = undefined;
        diffSpan = 'none';
      } else if (!earlier) {
        base = round.base;
        tree = round.tree;
        diffSpan = 'full';
      } else if (earlier.diffSpan === 'full' && earlier.base) {
        base = earlier.base;
        tree = round.tree;
        diffSpan = 'full';
      } else if (path === file.path && nextOldPath === file.oldPath) {
        // Only offer a latest-turn snapshot diff when the net path/oldPath still matches the latest turn's snapshot pair.
        base = round.base;
        tree = round.tree;
        diffSpan = 'latestOnly';
      } else {
        base = undefined;
        tree = undefined;
        diffSpan = 'none';
      }

      byPath.set(path, {
        path,
        oldPath: nextOldPath,
        status,
        added,
        removed,
        turnKeys,
        base,
        tree,
        diffSpan,
      });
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

/**
 * Picks the primary goal conclusion from the newest iteration (build/repair) turn that answered,
 * so post-pass improvement turns (`nothing`, `reverted`, `unfinished`, or single-lens `kept` tweaks)
 * never replace the main goal's own summary. Falls back to a `kept` improvement only when no iteration answered.
 */
export function latestKeptConclusion(
  turns: readonly LoopTurn[],
  rounds: LoopRoundsAnswer | null,
): LoopConclusion | null {
  const newestFirst = [...turns].reverse();
  const findIn = (list: readonly LoopTurn[]): LoopConclusion | null => {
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

/** Collects one-line summaries for each `kept` improvement turn that produced an answer. */
export function keptImprovementNotes(
  turns: readonly LoopTurn[],
  rounds: LoopRoundsAnswer | null,
): KeptImprovementNote[] {
  const notes: KeptImprovementNote[] = [];
  for (const turn of turns) {
    if (turn.kind !== 'improvement' || turn.it.outcome !== 'kept') continue;
    const round = roundOf(rounds, turn);
    const summary = answerLine(round?.answer ?? '');
    if (!summary) continue;
    notes.push({ turn, lens: turn.it.lens, round: turn.it.round, summary });
  }
  return notes;
}

/** MC-231: the turns whose work stayed, oldest first, each with the first line its agent answered ('' when none was kept). */
export function reportSteps(
  turns: readonly LoopTurn[],
  rounds: LoopRoundsAnswer | null,
): { turn: LoopTurn; index: number; summary: string }[] {
  return turns
    .map((turn, index) => ({ turn, index, summary: answerLine(roundOf(rounds, turn)?.answer ?? '') }))
    .filter(({ turn }) => isKeptTurn(turn));
}

/** Formats a signed delta (`+4`, `-2`, `0`). */
export function formatSignedDelta(delta: number): string {
  if (!Number.isFinite(delta) || delta === 0) return '0';
  if (delta > 0) return `+${delta}`;
  return `−${Math.abs(delta)}`;
}

/** Builds the complete derived report model for `LoopDetail`. */
export function buildLoopReport(
  loop: LoopRecord,
  rounds: LoopRoundsAnswer | null,
  paneOpen: boolean,
): LoopReportSummary {
  const { turns, loose } = loopTurns(loop);
  const review = loopReview(loop, paneOpen);
  const tone: LoopTone =
    loop.state === 'passed' ? 'done'
      : loop.state === 'failed' ? 'err'
        : loop.state === 'stopped' ? 'stop'
          : loop.state === 'paused' || loop.pausing || hasGuardFlags(loop) ? 'wait'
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

  const criteria: LoopCriteriaSummary = {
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
  const guard: LoopGuardSummary = {
    available: guardAvailable,
    unavailableReason: loop.guard?.unavailableReason,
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
  const latestJudgement = judgements.length > 0
    ? { judgement: judgements[judgements.length - 1]!, totalCount: judgements.length }
    : null;

  const deciding = loop.criteria.filter((c) => c.check.kind !== 'checklist');
  const allDecidingPassed = deciding.length > 0 && deciding.every((c) => c.status === 'passed');
  // Only a `met` the loop accepted counts: a `met` refused because the files changed while it was judged (`filesChanged`) is not
  // verification of what is there. Accepting raises an L5 criterion's evidence to L5 (every later check lowers it again); a loop
  // without L5 criteria has no such mark, so there only a loop that passed counts. Mirrors `LoopRecord::l5_verified` in Rust.
  const l5Criteria = deciding.filter((c) => c.level === 'L5');
  const metAccepted = l5Criteria.length > 0 ? l5Criteria.every((c) => c.evidence?.level === 'L5') : loop.state === 'passed';
  const l5Verified = allDecidingPassed && latestJudgement?.judgement.verdict === 'met' && metAccepted;
  const levelRank = (lvl: string | undefined): number => {
    switch (lvl) {
      case 'L5': return 5;
      case 'L4': return 4;
      case 'L3': return 3;
      case 'L2': return 2;
      case 'L1': return 1;
      default: return 0;
    }
  };
  let reachedLevel: CriterionLevel | null = l5Verified ? 'L5' : null;
  if (!reachedLevel) {
    let bestRank = 0;
    let bestLevel: CriterionLevel | null = null;
    for (const c of deciding) {
      if (c.status !== 'passed') continue;
      // Without a passing independent judgement (`l5Verified`), a criterion check alone reaches at most L4.
      const rawLvl = (c.evidence?.level || c.level) as CriterionLevel;
      const lvl: CriterionLevel = rawLvl === 'L5' ? 'L4' : rawLvl;
      const rank = levelRank(lvl);
      if (rank > bestRank) {
        bestRank = rank;
        bestLevel = lvl;
      }
    }
    reachedLevel = bestLevel;
  }

  const items = loop.improvements ?? [];
  const improvements: LoopImproveSummary = {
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
  // While a new iteration is still running, keep the most recent completed iteration's flaky tags
  // so criteria evidence from the last check does not lose its flaky indicator mid-run.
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
    reachedLevel,
    l5Verified,
    improvements,
    turns,
    looseJudgements: loose,
    issueTurnCount: turns.filter(isIssueTurn).length,
    improvementTurnCount: turns.filter((turn) => turn.kind === 'improvement').length,
    flakyCriteriaIds,
  };
}

// Control characters (excluding \t, \n, \r) plus Unicode bidirectional overrides/isolates (Trojan Source).
const CONTROL_AND_BIDI_RE = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F\u061C\u200E\u200F\u202A-\u202E\u2066-\u2069]/g;

function stripControlAndBidi(text: string): string {
  return text.replace(CONTROL_AND_BIDI_RE, '');
}

/**
 * Formats untrusted single-line text for Markdown export in linear O(N) time without regex
 * backtracking: strips control & Bidi override chars, collapses line breaks so it cannot forge
 * new Markdown blocks or checklist rows, and escapes `[`, `]`, `<`, `>`, and `` ` `` while
 * doubling immediately preceding backslashes to prevent escape bypasses.
 */
function markdownInlineText(text: string): string {
  const oneLine = stripControlAndBidi(text).replace(/[\r\n]+/g, ' ').trim();
  return oneLine.replace(/\\+([[\]<>`]?)|[[\]<>`]/g, (match, special: string | undefined) => {
    if (special === undefined) return '\\' + match;
    if (special === '') return match;
    const slashes = match.slice(0, -1);
    return slashes + slashes + '\\' + special;
  });
}

/**
 * Wraps untrusted text in a CommonMark code span fenced longer than any contained backtick run
 * in linear O(N) time without regex backtracking, preventing code-span breakout, line-break
 * injection, and Bidi spoofing.
 */
function markdownCodeSpan(text: string, max = 1000): string {
  let one = stripControlAndBidi(text).replace(/\s+/g, (ws) => (ws.includes('\n') || ws.includes('\r') ? ' ⏎ ' : ws));
  if (one.length === 0) return '';
  if (one.length > max) one = one.slice(0, max) + '…';
  let longest = 0;
  for (const run of one.match(/`+/g) ?? []) {
    if (run.length > longest) longest = run.length;
  }
  const fence = '`'.repeat(longest + 1);
  const needsPad =
    one.startsWith('`') ||
    one.endsWith('`') ||
    (one.startsWith(' ') && one.endsWith(' ') && one.trim().length > 0);
  const pad = needsPad ? ' ' : '';
  return fence + pad + one + pad + fence;
}

/** Closes an unclosed CommonMark fenced code block so subsequent report sections cannot be swallowed. */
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

/**
 * Escapes the start of each HTML block that only ends at its own closing mark (`<!--`, `<pre>`, `<script>`, `<style>`,
 * `<textarea>`, `<?`, `<!X`, `<![CDATA[`), outside fenced code: one left open would swallow the report's later sections where the
 * export is rendered with HTML on. Blocks that end at a blank line are left as they are.
 */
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
          // CommonMark: backtick fence info strings cannot contain backticks; otherwise the line is plain text, not a fence.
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
  const clean = escapeClosableHtmlBlocks(stripControlAndBidi(text).replace(/\r\n?/g, '\n'));
  if (clean.length <= max) return closeUnclosedFence(clean);
  const sliced = clean.slice(0, max).trimEnd();
  return `${closeUnclosedFence(sliced)}\n…`;
}

/** Generates a clean, shareable Markdown summary of the loop report for clipboard export. */
export function formatLoopReportMarkdown(
  loop: LoopRecord,
  rounds: LoopRoundsAnswer | null,
  t: Translate,
  options: { now?: number; paneOpen?: boolean; branch?: string | null } = {},
): string {
  const now = options.now ?? Date.now();
  const report = buildLoopReport(loop, rounds, options.paneOpen ?? false);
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

  const cleanGoal = closeUnclosedFence(escapeClosableHtmlBlocks(stripControlAndBidi(loop.goal).replace(/\r\n?/g, '\n').trim()));
  if (cleanGoal.length > 0) {
    lines.push(`## ${t('loop.ui.report.goalLabel')}`);
    for (const line of cleanGoal.split('\n')) {
      lines.push(`> ${line}`);
    }
    lines.push('');
  }

  // Key metrics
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
    const mergedBase = loop.mergedBaseBranch ? ` (${markdownCodeSpan(stripControlAndBidi(loop.mergedBaseBranch))})` : '';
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
  const safeBranch = options.branch ? markdownCodeSpan(options.branch) : '';
  if (safeBranch) metricRows.push(`- ${t('loop.ui.detail.branch', { branch: safeBranch })}`);
  const safeSha = loop.baseCommit ? markdownCodeSpan(loop.baseCommit.slice(0, 7)) : '';
  if (safeSha) metricRows.push(`- ${t('loop.ui.detail.baseCommit', { sha: safeSha })}`);
  lines.push(...metricRows, '');

  // Criteria scorecard
  if (loop.criteria.length > 0) {
    lines.push(`## ${t('loop.ui.report.criteriaTitle')}`);
    for (const c of loop.criteria) {
      const box = c.status === 'passed' ? '[x]' : '[ ]';
      const detail = markdownCodeSpan(criterionDetail(c, t));
      const summary = c.evidence?.summary ? markdownInlineText(c.evidence.summary) : '';
      const ev = summary ? ` — ${summary}` : '';
      const dur = formatDurationMs(c.evidence?.durationMs);
      const tail = [detail, dur ? `(${dur})` : ''].filter(Boolean).join(' ');
      lines.push(`- ${box} ${markdownInlineText(criterionTitle(c))}${ev}${tail ? ' ' + tail : ''}`);
    }
    lines.push('');
  }

  // Guard warnings (always surfaced even when test counts are present)
  const guardFlags = loop.guard?.flags ?? [];
  const guardTouched = loop.guard?.touched ?? [];
  if (report.guard.available && (guardFlags.length > 0 || guardTouched.length > 0 || report.guard.skipsAdded > 0)) {
    lines.push(`## ${t('loop.ui.guard.title')}`);
    for (const flag of guardFlags) {
      lines.push(`- ${markdownInlineText(guardFlagWords(flag, t))}`);
    }
    if (report.guard.skipsAdded > 0) {
      lines.push(`- ${t('loop.ui.guard.skips', { count: report.guard.skipsAdded })}`);
    }
    if (guardTouched.length > 0) {
      const files = guardTouched.map((file) => markdownCodeSpan(file) || '`?`').join(', ');
      lines.push(`- ${t('loop.ui.guard.touched')}: ${files}`);
    }
    lines.push('');
  }

  // Judge verdict
  if (report.latestJudgement) {
    const j = report.latestJudgement.judgement;
    const verdict = verdictChip(j, t);
    const who = [judgeName(j.agent), j.model].filter(Boolean).map((s) => markdownInlineText(String(s))).filter(Boolean).join(' · ');
    const levelTag = report.l5Verified ? ' [L5]' : '';
    lines.push(`## ${t('loop.ui.judge.title')}`);
    lines.push(`- **${verdict.label}**${levelTag}${who ? ` (${who})` : ''}`);
    const reasonText = stripControlAndBidi(j.reason).replace(/\r\n?/g, '\n').trim();
    if (reasonText) {
      const reasonLines = reasonText.split('\n');
      if (reasonLines.length === 1) {
        lines.push(`- ${markdownInlineText(reasonLines[0]!)}`);
      } else {
        for (const line of reasonLines) {
          lines.push(`> ${markdownInlineText(line)}`);
        }
      }
    }
    lines.push('');
  }

  // Improvements (including each kept lens's concise takeaway)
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

  // Final conclusion (goal implementation summary)
  if (report.conclusion) {
    lines.push(`## ${t('loop.ui.report.conclusionTitle')}`);
    lines.push(truncateMarkdownExcerpt(report.conclusion.answer, 1500));
    lines.push('');
  }

  // Changed files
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

  // Peer agent notes sent during the loop (if any)
  if ((loop.agentNotes?.length ?? 0) > 0) {
    lines.push(`## ${t('loop.ui.notes.title')}`);
    for (const note of loop.agentNotes ?? []) {
      lines.push(`- **${markdownInlineText(note.from)}**: ${markdownInlineText(note.text)}`);
    }
    lines.push('');
  }

  // Brief turn summary if no conclusion text was loaded
  if (!report.conclusion && report.turns.length > 0) {
    lines.push(`## ${t('loop.ui.report.timelineTitle')}`);
    for (const turn of report.turns) {
      const round = roundOf(rounds, turn);
      const summary = markdownInlineText(answerLine(round?.answer ?? ''));
      const title = turn.kind === 'improvement'
        ? `${markdownInlineText(improvementName(loop, turn.it, t))} (${t('loop.ui.improve.round', { n: turn.it.round })})`
        : t('loop.ui.iterationNumber', { n: turn.it.n });
      const status = markdownInlineText(turn.kind === 'improvement' ? improvementChip(turn.it, t).label : turn.it.outcome);
      lines.push(`- ${title} · ${status}${summary ? ` — ${summary}` : ''}`);
    }
    lines.push('');
  }

  return lines.join('\n').trimEnd() + '\n';
}

export type { LoopRound };
