import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import en from '@locales/en.json';
import loopDetailSource from './LoopDetail.tsx?raw';
import { LoopDetail } from './LoopDetail';
import { LoopCriteriaCard, LoopMetricCards, LoopOutcomeSummary, LoopReportHero } from './LoopReportSummary';
import { formatLoopReportMarkdown } from './report';
import type { LoopRound, LoopRoundsAnswer } from './rounds';
import type { Criterion, LoopIteration, LoopRecord } from './types';

const t = translator([en as Record<string, string>]);

function makeLoop(over: Partial<LoopRecord> = {}): LoopRecord {
  return {
    id: 'loop-perf-1',
    paneId: 'p1',
    workspaceId: 'w1',
    title: 'Performance test loop',
    goal: 'Keep loop report export and rendering fast.',
    state: 'passed',
    phase: 'done',
    bot: 'cloud',
    criteria: [
      {
        id: 'c1',
        text: 'Unit tests',
        check: { kind: 'command', name: 'test', command: 'npm test', cwd: 'native/windows/web' },
        level: 'L2',
        status: 'passed',
        evidence: { level: 'L2', summary: '100 passed', durationMs: 1200 },
      },
    ],
    limits: { maxIterations: 50, maxMinutes: 120, maxCostUsd: 10 },
    iterations: [
      {
        n: 1,
        kind: 'build',
        runId: 'run-1',
        startedAt: '2026-12-01T01:00:00Z',
        finishedAt: '2026-12-01T01:02:00Z',
        outcome: 'passed',
        failed: [],
        changedFiles: 1,
        added: 10,
        removed: 2,
        costUsd: 0.2,
      },
    ],
    guard: { protectedFiles: 20, touched: [], testsAtStart: 100, testsNow: 105, skipsAdded: 0, flags: [] },
    costUsd: 0.2,
    startedAt: '2026-12-01T01:00:00Z',
    finishedAt: '2026-12-01T01:02:00Z',
    stopReason: 'passed',
    baseCommit: 'abcdef123456',
    ...over,
  };
}

describe('loop report performance', () => {
  it('sanitizes long backslash and whitespace runs in linear time without quadratic regex backtracking', () => {
    const manySlashes = '\\'.repeat(40_000);
    const manySpaces = ' '.repeat(40_000);
    const loop = makeLoop({
      title: `${manySlashes}report`,
      criteria: [
        {
          id: 'c1',
          text: 'Check',
          check: { kind: 'command', name: 'test', command: `${manySpaces}echo ok\nnext` },
          level: 'L2',
          status: 'passed',
          evidence: {
            level: 'L2',
            summary: `${manySlashes}done and \\\\[link](https://evil.example)`,
            durationMs: 400,
          },
        },
      ],
    });
    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': {
          runId: 'run-1',
          asked: 'Fix it',
          plan: [],
          said: [],
          uses: {},
          helpers: [],
          answer: 'Done.',
          base: 'b0',
          tree: 't1',
          files: [{ path: `src/${manySpaces}a.ts`, status: 'M', added: 2, removed: 1 }],
          more: 0,
          checks: [],
          live: false,
        },
      },
      live: null,
    };

    const start = performance.now();
    const md = formatLoopReportMarkdown(loop, rounds, t, {
      now: Date.parse('2026-12-01T01:02:00Z'),
    });
    const elapsedMs = performance.now() - start;

    // Previously took >2,000ms on 40k-char inputs due to O(N^2) backtracking; linear O(N) finishes in a few ms.
    expect(elapsedMs).toBeLessThan(300);
    // Exact escaping & truncation semantics are preserved (2 literal backslashes before `[` -> 4 doubled + 1 escape = 5).
    expect(md).toContain(`${manySlashes}report`);
    expect(md).toContain(`${manySlashes}done and \\\\\\\\\\[link\\](https://evil.example)`);
    expect(md).toContain('…`');
  });

  it('memoizes report summary sections and renders a large 50-turn / 250-file report without O(T^2) per-turn index scans', () => {
    const reactMemo = Symbol.for('react.memo');
    expect((LoopReportHero as { $$typeof?: symbol }).$$typeof).toBe(reactMemo);
    expect((LoopMetricCards as { $$typeof?: symbol }).$$typeof).toBe(reactMemo);
    expect((LoopCriteriaCard as { $$typeof?: symbol }).$$typeof).toBe(reactMemo);
    expect((LoopOutcomeSummary as { $$typeof?: symbol }).$$typeof).toBe(reactMemo);

    // LoopDetail avoids O(T^2) turns.indexOf(turn) inside render and passes stable memoized callbacks to sections.
    expect(loopDetailSource).not.toContain('turns.indexOf(turn)');
    expect(loopDetailSource).toContain('turnIndexByKey');
    expect(loopDetailSource).toContain('onViewPane={handleViewPane}');

    const criteria: Criterion[] = Array.from({ length: 50 }, (_, i) => ({
      id: `c-${i}`,
      text: `Criterion ${i}`,
      check: { kind: 'command', name: `c-${i}`, command: `npm test -- ${i}` },
      level: 'L2',
      status: 'passed',
      evidence: { level: 'L2', summary: `${i + 1} passed`, durationMs: 300 },
    }));
    const iterations: LoopIteration[] = Array.from({ length: 50 }, (_, i) => ({
      n: i + 1,
      kind: i === 0 ? 'build' : 'repair',
      runId: `run-${i + 1}`,
      startedAt: new Date(Date.parse('2026-12-01T01:00:00Z') + i * 60_000).toISOString(),
      finishedAt: new Date(Date.parse('2026-12-01T01:00:30Z') + i * 60_000).toISOString(),
      outcome: i === 49 ? 'passed' : 'failed',
      failed: i === 49 ? [] : ['c-0'],
      changedFiles: 5,
      added: 20,
      removed: 4,
      costUsd: 0.05,
    }));
    const roundMap: Record<string, LoopRound> = {};
    for (let i = 0; i < 50; i++) {
      roundMap[`run-${i + 1}`] = {
        runId: `run-${i + 1}`,
        asked: `Turn ${i + 1}`,
        plan: [],
        said: [],
        uses: { edit: 5 },
        helpers: [],
        answer: `Completed turn ${i + 1}.`,
        base: `b${i}`,
        tree: `b${i + 1}`,
        files: Array.from({ length: 5 }, (_, j) => ({
          path: `packages/mod-${i % 10}/src/file-${i * 5 + j}.ts`,
          status: 'A',
          added: 4,
          removed: 0,
        })),
        more: 0,
        checks: [],
        live: false,
      };
    }

    const largeLoop = makeLoop({
      criteria,
      baseline: { at: '2026-12-01T00:59:00Z', passed: criteria.map((c) => c.id), failed: [] },
      iterations,
    });
    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t } as unknown as AppServices;

    const start = performance.now();
    const html = renderToStaticMarkup(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(LoopDetail, { loop: largeLoop, initialRounds: { rounds: roundMap, live: null } }),
      ),
    );
    const elapsedMs = performance.now() - start;

    expect(elapsedMs).toBeLessThan(500);
    expect(html).toContain('data-testid="loop-report-files"');
    expect(html).toContain('data-testid="loop-report-files-search"');
    expect(html.match(/data-testid="loop-iteration"/g)).toHaveLength(50);
    // Only the newest turn renders an expanded round body by default; the other 49 collapsed turns skip whyTurn work.
    expect(html.match(/data-testid="loop-round-body"/g)).toHaveLength(1);
  });
});
