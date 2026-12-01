import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import ko from '@locales/ko.json';
import loopsCss from './loops.css?raw';
import { LoopDetail } from './LoopDetail';
import {
  aggregateChangedFiles, buildLoopReport, diffShare, filterTurns, formatLoopReportMarkdown,
  formatSignedDelta, isIssueTurn, isKeptTurn, isLongGoal, keptImprovementNotes, latestKeptConclusion,
  reportHeadlineKey, splitFilePath,
} from './report';
import { loopTurns, type LoopRound, type LoopRoundsAnswer } from './rounds';
import type { LoopIteration, LoopRecord } from './types';

const t = translator([ko as Record<string, string>]);

const iter = (n: number, at: string, over: Partial<LoopIteration> = {}): LoopIteration => ({
  n,
  kind: n === 1 ? 'build' : 'repair',
  runId: `run-${n}`,
  startedAt: at,
  finishedAt: at,
  outcome: 'passed',
  failed: [],
  changedFiles: 2,
  added: 20,
  removed: 5,
  costUsd: 0.35,
  ...over,
});

const makeLoop = (over: Partial<LoopRecord> = {}): LoopRecord => ({
  id: 'loop-report-1',
  paneId: 'p1',
  workspaceId: 'w1',
  title: '루프 결과 리포트 개선',
  goal: '루프 결과 리포트를 한눈에 보기 쉽게 디자인과 사용성을 개선합니다.',
  state: 'passed',
  phase: 'done',
  bot: 'cloud',
  criteria: [
    {
      id: 'c1',
      text: '타입 검사 통과',
      check: { kind: 'command', name: 'typecheck', command: 'npm run typecheck', cwd: 'native/windows/web' },
      level: 'L1',
      status: 'passed',
      evidence: { level: 'L1', summary: '0 errors', durationMs: 1200 },
    },
    {
      id: 'c2',
      text: '단위 테스트 통과',
      check: { kind: 'command', name: 'test', command: 'npm test', cwd: 'native/windows/web' },
      level: 'L2',
      status: 'passed',
      evidence: { level: 'L2', summary: '922 passed', durationMs: 4100 },
    },
  ],
  limits: { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 },
  iterations: [
    iter(1, '2026-12-01T01:00:00Z', { outcome: 'failed', failed: ['c2'], changedFiles: 3, added: 60, removed: 12, costUsd: 0.45 }),
    iter(2, '2026-12-01T01:08:00Z', { outcome: 'passed', failed: [], changedFiles: 2, added: 24, removed: 6, costUsd: 0.35 }),
  ],
  guard: { protectedFiles: 18, touched: [], testsAtStart: 310, testsNow: 314, skipsAdded: 0, flags: [] },
  costUsd: 0.95,
  startedAt: '2026-12-01T01:00:00Z',
  finishedAt: '2026-12-01T01:15:00Z',
  stopReason: 'passed',
  baseCommit: 'a91c2e0f1234',
  ...over,
});

const makeRound = (runId: string, over: Partial<LoopRound> = {}): LoopRound => ({
  runId,
  asked: 'Implement the report redesign',
  plan: [
    { text: 'Design report model', status: 'completed', files: 1 },
    { text: 'Render scorecard & summary', status: 'completed', files: 2 },
  ],
  said: [{ at: '2026-12-01T01:02:00Z', text: 'Checking existing loop styles first.' }],
  uses: { read: 6, edit: 4, command: 3 },
  helpers: [],
  answer: '핵심 요약과 검증 스코어카드를 추가하고 모든 테스트를 통과시켰습니다.',
  base: 'tree-0',
  tree: 'tree-1',
  files: [
    { path: 'native/windows/web/src/loops/LoopDetail.tsx', status: 'M', added: 40, removed: 15 },
    { path: 'native/windows/web/src/loops/report.ts', status: 'A', added: 85, removed: 0 },
  ],
  more: 0,
  checks: [
    { id: 'c1', passed: true, summary: '0 errors', durationMs: 1200 },
    { id: 'c2', passed: true, summary: '922 passed', durationMs: 4100 },
  ],
  live: false,
  ...over,
});

describe('loop result report pure model', () => {
  it('picks accurate verdict headlines without contradicting passed criteria or setup failures', () => {
    expect(reportHeadlineKey({ state: 'passed' }, 'open')).toBe('loop.ui.report.headline.passedReview');
    expect(reportHeadlineKey({ state: 'passed' }, 'merged')).toBe('loop.ui.report.headline.passedMerged');
    expect(reportHeadlineKey({ state: 'passed' }, null)).toBe('loop.ui.report.headline.passed');
    expect(reportHeadlineKey({ state: 'stopped' }, null)).toBe('loop.ui.report.headline.stopped');
    expect(reportHeadlineKey({ state: 'paused' }, null)).toBe('loop.ui.report.headline.paused');
    expect(reportHeadlineKey({ state: 'running' }, null)).toBe('loop.ui.report.headline.running');

    // Failure headlines distinguish setup errors, unrunnable checks, judge refusals, and failing criteria.
    expect(reportHeadlineKey({ state: 'failed', stopReason: 'prepareFailed' }, null)).toBe('loop.ui.report.headline.failedPrepare');
    expect(reportHeadlineKey({ state: 'failed', stopReason: 'criterionUnrunnable' }, null)).toBe('loop.ui.report.headline.failedUnrunnable');
    expect(reportHeadlineKey(makeLoop({
      state: 'failed',
      stopReason: 'maxIterations',
      judgements: [{ at: '2026-12-01T01:10:00Z', verdict: 'notMet', reason: '부족함', costUsd: 0.1 }],
    }), null)).toBe('loop.ui.report.headline.failedJudge');
    expect(reportHeadlineKey(makeLoop({
      state: 'failed',
      stopReason: 'maxIterations',
      judgements: [],
    }), null)).toBe('loop.ui.report.headline.failedUnmet');
    expect(reportHeadlineKey(makeLoop({
      state: 'failed',
      stopReason: 'sameFailure',
      criteria: [{ id: 'c1', text: 'Test', check: { kind: 'command', command: 'npm test' }, level: 'L2', status: 'failed' }],
    }), null)).toBe('loop.ui.report.headline.failed');
  });

  it('deduplicates kept changed files, preserves firstBase -> lastTree cumulative diff span, and excludes non-kept improvements', () => {
    const loop = makeLoop({
      improvements: [
        { round: 1, lens: 'security', runId: 'imp-1', startedAt: '2026-12-01T01:10:00Z', finishedAt: '2026-12-01T01:12:00Z', outcome: 'kept', changedFiles: 1, added: 10, removed: 2, costUsd: 0.1 },
        { round: 1, lens: 'correctness', runId: 'imp-nothing', startedAt: '2026-12-01T01:12:00Z', finishedAt: '2026-12-01T01:13:00Z', outcome: 'nothing', changedFiles: 0, added: 0, removed: 0, costUsd: 0.02 },
        { round: 1, lens: 'performance', runId: 'imp-unfinished', startedAt: '2026-12-01T01:13:00Z', outcome: 'unfinished', changedFiles: 1, added: 15, removed: 5, costUsd: 0.04 },
        { round: 1, lens: 'ux', runId: 'imp-2', startedAt: '2026-12-01T01:14:00Z', finishedAt: '2026-12-01T01:15:00Z', outcome: 'reverted', changedFiles: 1, added: 99, removed: 50, costUsd: 0.05, failed: ['c2'] },
      ],
    });
    const { turns } = loopTurns(loop);
    expect(turns.map((turn) => [turn.key, isKeptTurn(turn)])).toEqual([
      ['i1', true],
      ['i2', true],
      ['m1-security', true],
      ['m1-correctness', false],
      ['m1-performance', false],
      ['m1-ux', false],
    ]);

    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': makeRound('run-1', {
          base: 'b0', tree: 't1',
          files: [
            { path: 'src/report.ts', status: 'A', added: 50, removed: 0 },
            { path: 'src/temp.ts', status: 'A', added: 10, removed: 0 },
            { path: 'src/old.ts', status: 'M', added: 4, removed: 2 },
          ],
        }),
        'run-2': makeRound('run-2', {
          base: 't1', tree: 't2',
          files: [
            { path: 'src/report.ts', status: 'M', added: 12, removed: 3 },
            { path: 'src/temp.ts', status: 'D', added: 0, removed: 10 },
            { path: 'src/renamed.ts', oldPath: 'src/old.ts', status: 'R', added: 2, removed: 1 },
          ],
        }),
        'imp-1': makeRound('imp-1', {
          base: 't2', tree: 't3',
          files: [{ path: 'src/report.ts', status: 'M', added: 8, removed: 1 }],
        }),
        'imp-unfinished': makeRound('imp-unfinished', {
          base: 't3', tree: 't3u',
          files: [{ path: 'src/unfinished-only.ts', status: 'A', added: 15, removed: 0 }],
        }),
        'imp-2': makeRound('imp-2', {
          base: 't3', tree: 't4',
          files: [{ path: 'src/reverted-only.ts', status: 'A', added: 99, removed: 0 }],
        }),
      },
      live: null,
    };

    const summary = aggregateChangedFiles(turns, rounds);
    expect(summary.fromRounds).toBe(true);
    expect(summary.files).toBe(2);
    // Notice `base` stays at the earliest touching turn (`b0`) while `tree` advances to the last kept turn (`t3`/`t2`).
    expect(summary.uniqueFiles.map((f) => [f.path, f.status, f.oldPath, f.added, f.removed, f.base, f.tree, f.diffSpan, f.turnKeys])).toEqual([
      ['src/report.ts', 'A', undefined, 70, 4, 'b0', 't3', 'full', ['i1', 'i2', 'm1-security']],
      ['src/renamed.ts', 'R', 'src/old.ts', 6, 3, 'b0', 't2', 'full', ['i1', 'i2']],
    ]);
    expect(summary.uniqueFiles.some((f) => f.path === 'src/reverted-only.ts')).toBe(false);
    expect(summary.uniqueFiles.some((f) => f.path === 'src/unfinished-only.ts')).toBe(false);
    expect(summary.added).toBe(76);
    expect(summary.removed).toBe(7);

    // Fallback when rounds are not loaded still excludes reverted, nothing, and unfinished improvements.
    const fallback = aggregateChangedFiles(turns, null);
    expect(fallback.fromRounds).toBe(false);
    expect(fallback.files).toBe(6); // 3 + 2 + 1 kept
    expect(fallback.added).toBe(94); // 60 + 24 + 10
  });

  it('marks diffSpan as latestOnly when an earlier touching turn lacked snapshots, and none when the latest lacks snapshots', () => {
    const loop = makeLoop();
    const { turns } = loopTurns(loop);
    const partialRounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': makeRound('run-1', {
          base: undefined, tree: undefined,
          files: [
            { path: 'src/partial.ts', status: 'M', added: 10, removed: 2 },
            { path: 'src/missing-last.ts', status: 'M', added: 4, removed: 1 },
          ],
        }),
        'run-2': makeRound('run-2', {
          base: 't1', tree: 't2',
          files: [{ path: 'src/partial.ts', status: 'M', added: 3, removed: 1 }],
        }),
      },
      live: null,
    };
    const partial = aggregateChangedFiles(turns, partialRounds);
    const partialFile = partial.uniqueFiles.find((f) => f.path === 'src/partial.ts');
    const missingLast = partial.uniqueFiles.find((f) => f.path === 'src/missing-last.ts');
    expect(partialFile).toMatchObject({ base: 't1', tree: 't2', diffSpan: 'latestOnly', turnKeys: ['i1', 'i2'] });
    expect(missingLast).toMatchObject({ base: undefined, tree: undefined, diffSpan: 'none' });
  });

  it('picks the newest goal/repair iteration answer for the final summary and keeps improvement notes separate', () => {
    const loop = makeLoop({
      improvements: [
        { round: 1, lens: 'security', runId: 'imp-sec', startedAt: '2026-12-01T01:10:00Z', outcome: 'kept', changedFiles: 1, added: 5, removed: 1, costUsd: 0.05 },
        { round: 1, lens: 'correctness', runId: 'imp-corr', startedAt: '2026-12-01T01:11:00Z', outcome: 'nothing', changedFiles: 0, added: 0, removed: 0, costUsd: 0.02 },
        { round: 1, lens: 'ux', runId: 'imp-ux', startedAt: '2026-12-01T01:12:00Z', outcome: 'nothing', changedFiles: 0, added: 0, removed: 0, costUsd: 0.02 },
      ],
    });
    const { turns } = loopTurns(loop);
    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': makeRound('run-1', { answer: '초기 구현 답변' }),
        'run-2': makeRound('run-2', { answer: '목표 기능 구현과 단위 테스트 수정 완료' }),
        'imp-sec': makeRound('imp-sec', { answer: 'XSS 방어 로직을 보강했습니다.' }),
        'imp-corr': makeRound('imp-corr', { answer: '추가로 고칠 것이 없습니다.' }),
        'imp-ux': makeRound('imp-ux', { answer: 'UX 관점에서 고칠 것이 없습니다.' }),
      },
      live: null,
    };

    // Main final conclusion must stay on iteration 2 (the goal result), never `nothing` or a single-lens improvement.
    const conclusion = latestKeptConclusion(turns, rounds);
    expect(conclusion?.turn.key).toBe('i2');
    expect(conclusion?.answer).toBe('목표 기능 구현과 단위 테스트 수정 완료');

    // Kept improvement takeaways are collected separately so they still appear under Improvements.
    const notes = keptImprovementNotes(turns, rounds);
    expect(notes.map((n) => [n.lens, n.summary])).toEqual([['security', 'XSS 방어 로직을 보강했습니다.']]);

    // When no iteration has an answer, fall back to a kept improvement (never `nothing`).
    const fallbackRounds: LoopRoundsAnswer = {
      rounds: {
        'imp-sec': makeRound('imp-sec', { answer: 'XSS 방어 로직을 보강했습니다.' }),
        'imp-ux': makeRound('imp-ux', { answer: '고칠 것이 없습니다.' }),
      },
      live: null,
    };
    expect(latestKeptConclusion(turns, fallbackRounds)?.turn.key).toBe('m1-security');
  });

  it('splits file paths, computes diff bar shares, detects long goals, and filters turns accurately', () => {
    expect(splitFilePath('native/windows/web/src/loops/LoopDetail.tsx')).toEqual({
      dir: 'native/windows/web/src/loops/',
      name: 'LoopDetail.tsx',
    });
    expect(splitFilePath('README.md')).toEqual({ dir: '', name: 'README.md' });
    expect(diffShare(30, 10)).toEqual({ addPct: 75, delPct: 25 });
    expect(diffShare(0, 0)).toEqual({ addPct: 0, delPct: 0 });
    expect(formatSignedDelta(4)).toBe('+4');
    expect(formatSignedDelta(-2)).toBe('−2');
    expect(formatSignedDelta(0)).toBe('0');
    expect(isLongGoal('짧은 목표')).toBe(false);
    expect(isLongGoal('1\n2\n3\n4')).toBe(true);
    expect(isLongGoal('a'.repeat(245))).toBe(true);

    const loop = makeLoop({
      improvements: [
        { round: 1, lens: 'security', runId: 'imp-1', startedAt: '2026-12-01T01:10:00Z', outcome: 'kept', changedFiles: 1, added: 5, removed: 0, costUsd: 0.1 },
        { round: 1, lens: 'ux', runId: 'imp-2', startedAt: '2026-12-01T01:12:00Z', outcome: 'reverted', changedFiles: 1, added: 3, removed: 2, costUsd: 0.05 },
      ],
    });
    const { turns } = loopTurns(loop);
    expect(turns.map(isIssueTurn)).toEqual([true, false, false, true]);
    expect(filterTurns(turns, 'issues').map((turn) => turn.key)).toEqual(['i1', 'm1-ux']);
    expect(filterTurns(turns, 'improvements').map((turn) => turn.key)).toEqual(['m1-security', 'm1-ux']);
    expect(filterTurns(turns, 'all')).toHaveLength(4);
  });

  it('computes full report stats including new-test satisfaction and generates shareable Markdown with goal summary + improvement notes', () => {
    const loop = makeLoop({
      requireNewTest: true,
      baseline: { at: '2026-12-01T01:00:00Z', passed: ['c1', 'c2'], failed: [] },
      judgements: [
        { at: '2026-12-01T01:09:00Z', verdict: 'met', reason: '목표와 테스트가 모두 충분합니다.', agent: 'codex', model: 'gpt-5', costUsd: 0.1 },
      ],
      improvements: [
        { round: 1, lens: 'security', runId: 'imp-1', startedAt: '2026-12-01T01:10:00Z', outcome: 'kept', changedFiles: 1, added: 5, removed: 1, costUsd: 0.05 },
        { round: 1, lens: 'ux', runId: 'imp-ux', startedAt: '2026-12-01T01:12:00Z', outcome: 'nothing', changedFiles: 0, added: 0, removed: 0, costUsd: 0.02 },
      ],
    });
    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-2': makeRound('run-2', { answer: '핵심 요약과 검증 스코어카드를 추가하고 모든 테스트를 통과시켰습니다.' }),
        'imp-1': makeRound('imp-1', {
          answer: '보안 관점의 XSS 이스케이프를 검증했습니다.',
          files: [{ path: 'native/windows/web/src/loops/report.ts', status: 'M', added: 5, removed: 1 }],
        }),
        'imp-ux': makeRound('imp-ux', { answer: '고칠 것이 없습니다.', files: [] }),
      },
      live: null,
    };

    const report = buildLoopReport(loop, rounds, true);
    expect(report.criteria.passed).toBe(2);
    expect(report.criteria.newTestAdded).toBe(true);
    expect(report.criteria.newTestCount).toBe(4);
    expect(report.guard.testsDelta).toBe(4);
    expect(report.improvements.kept).toBe(1);
    expect(report.latestJudgement?.judgement.verdict).toBe('met');

    const md = formatLoopReportMarkdown(loop, rounds, t, {
      now: Date.parse('2026-12-01T01:15:00Z'),
      paneOpen: true,
      branch: 'mighty/report-ui',
    });
    expect(md).toContain('# 루프 결과 리포트 개선');
    expect(md).toContain('통과했습니다 · 변경을 검토하고 병합하세요');
    expect(md).toContain('테스트 310 → 314 (+4)');
    expect(md).toContain('- [x] 단위 테스트 통과 — 922 passed');
    expect(md).toContain('목표와 테스트가 모두 충분합니다.');
    // Final summary holds the goal turn's answer, while kept improvement appears under Improvements.
    expect(md).toContain('## 최종 요약\n핵심 요약과 검증 스코어카드를 추가하고 모든 테스트를 통과시켰습니다.');
    expect(md).toContain('보안 관점의 XSS 이스케이프를 검증했습니다.');
    expect(md).not.toContain('고칠 것이 없습니다.');
    expect(md).toContain('native/windows/web/src/loops/LoopDetail.tsx');
  });
});

describe('loop result report rendering & design constraints', () => {
  it('renders executive hero, KPI cards, verification scorecard, goal-first summary, kept improvement notes, and multi-turn cumulative file metadata', () => {
    const store = new Store();
    store.dispatch({
      kind: 'snapshot',
      snapshot: {
        workspaces: [],
        sessions: [{ id: 'p1', title: 'Bot Pane', kind: 'claude', paneWorktree: { branch: 'mighty/loop-report' } }],
        theme: 'dark',
      } as unknown as Parameters<Store['dispatch']>[0] extends { kind: 'snapshot'; snapshot: infer S } ? S : never,
    });
    const services = { bridge: { call: () => Promise.resolve(null) }, store, t } as unknown as AppServices;
    const loop = makeLoop({
      goal: '첫째 줄 목표\n둘째 줄 세부 조건\n셋째 줄 디자인 요구\n넷째 줄 사용성 요구',
      requireNewTest: true,
      baseline: { at: '2026-12-01T01:00:00Z', passed: ['c1'], failed: ['c2'] },
      judgements: [
        { at: '2026-12-01T01:09:00Z', verdict: 'met', reason: '독립 판정 통과', agent: 'codex', model: 'gpt-5', costUsd: 0.1 },
      ],
      improvements: [
        { round: 1, lens: 'security', runId: 'imp-1', startedAt: '2026-12-01T01:10:00Z', outcome: 'kept', changedFiles: 1, added: 5, removed: 1, costUsd: 0.05 },
        { round: 1, lens: 'ux', runId: 'imp-2', startedAt: '2026-12-01T01:12:00Z', outcome: 'nothing', changedFiles: 0, added: 0, removed: 0, costUsd: 0.02 },
      ],
      improveEnd: 'rounds',
    });
    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': makeRound('run-1', { base: 'b0', tree: 't1', answer: '첫 구현 완료' }),
        'run-2': makeRound('run-2', { base: 't1', tree: 't2', answer: '단위 테스트 수정 완료' }),
        'imp-1': makeRound('imp-1', {
          base: 't2', tree: 't3',
          answer: '보안 개선 반영 완료',
          files: [{ path: 'native/windows/web/src/loops/report.ts', status: 'M', added: 5, removed: 1 }],
        }),
        'imp-2': makeRound('imp-2', { base: 't3', tree: 't3', answer: 'UX 관점에서 고칠 것이 없습니다.', files: [] }),
      },
      live: null,
    };

    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop, initialRounds: rounds })),
    );

    // Executive hero, long goal collapse toggle, copy report action, and review CTA
    expect(html).toContain('data-testid="loop-report-hero"');
    expect(html).toContain('통과했습니다 · 변경을 검토하고 병합하세요');
    expect(html).toContain('data-testid="loop-goal-toggle"');
    expect(html).toContain('data-testid="loop-copy-report"');
    expect(html).toContain('data-testid="loop-detail-review-open"');

    // KPI metric scorecard with criteria ratio, net file changes, and test delta
    expect(html).toContain('data-testid="loop-metric-cards"');
    expect(html).toContain('2 / 2');
    expect(html).toContain('테스트 310 → 314 (+4)');
    expect(html).toContain('새 테스트 추가됨 (+4)');

    // Verification scorecard surfaces inline evidence & duration without needing hover
    expect(html).toContain('922 passed');
    expect(html).toContain('4.1s');
    expect(html).toContain('native/windows/web · npm test');
    expect(html).not.toContain('loop-criterion-level');

    // Final conclusion shows the goal turn's answer (iteration 2), NOT the trailing `nothing` UX turn or single-lens tweak.
    const conclusionStart = html.indexOf('data-testid="loop-report-conclusion"');
    const insightsStart = html.indexOf('class="loop-report-insights"');
    const conclusionHtml = html.slice(conclusionStart, insightsStart);
    expect(conclusionHtml).toContain('단위 테스트 수정 완료');
    expect(conclusionHtml).not.toContain('UX 관점에서 고칠 것이 없습니다.');
    expect(conclusionHtml).not.toContain('보안 개선 반영 완료');

    // Kept improvement summary appears inside the Improvement card's notes list.
    expect(html).toContain('data-testid="loop-report-lens-notes"');
    expect(html).toContain('보안 개선 반영 완료');
    expect(html).toContain('data-testid="loop-report-judge"');
    expect(html).toContain('독립 판정 통과');
    expect(html.match(/data-testid="loop-report-lens"/g)).toHaveLength(2);

    // Aggregated changed files carry cumulative diff span and multi-turn badge.
    expect(html).toContain('data-testid="loop-report-files"');
    expect(html).toContain('data-diff-span="full"');
    expect(html).toContain('data-testid="loop-report-file-turns"');
    expect(html).toContain('3턴');

    // Journey stepper, filters, and expand/collapse-all controls
    expect(html).toContain('data-testid="loop-strip"');
    expect(html).toContain('data-testid="loop-filter-all"');
    expect(html).toContain('data-testid="loop-filter-issues"');
    expect(html).toContain('data-testid="loop-filter-improvements"');
    expect(html).toContain('data-testid="loop-toggle-all"');

    // Inverted pyramid order inside expanded turn card: result appears before why/plan/work
    const bodyStart = html.indexOf('data-testid="loop-round-body"');
    const bodyHtml = html.slice(bodyStart);
    expect(bodyHtml.indexOf('data-testid="loop-round-result"')).toBeLessThan(bodyHtml.indexOf('data-testid="loop-round-why"'));
    expect(bodyHtml.indexOf('data-testid="loop-round-changes"')).toBeLessThan(bodyHtml.indexOf('data-testid="loop-round-plan"'));

    // Failed loop where all criteria passed but judge refused shows a non-contradictory headline.
    const judgeFailedHtml = renderToStaticMarkup(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(LoopDetail, {
          loop: makeLoop({
            state: 'failed',
            stopReason: 'maxIterations',
            judgements: [{ at: '2026-12-01T01:10:00Z', verdict: 'notMet', reason: '목표 누락', costUsd: 0.1 }],
          }),
        }),
      ),
    );
    expect(judgeFailedHtml).toContain('기준은 통과했지만 목표 판정을 넘지 못했습니다');
    expect(judgeFailedHtml).not.toContain('완료 기준을 모두 통과하지 못했습니다');
  });

  it('obeys the card styling rule (no colored left-border accent stripes in loops.css)', () => {
    const css = loopsCss.replace(/\/\*[\s\S]*?\*\//g, '');
    expect(css).not.toMatch(/border-left(?:-color|-width)?\s*:/i);
    expect(css).not.toMatch(/border-inline-start(?:-color|-width)?\s*:/i);
    expect(css).not.toMatch(/box-shadow\s*:[^;]*inset\s+\d+px\s+0\s+0/i);
  });
});
