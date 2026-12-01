import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import en from '@locales/en.json';
import { LoopDetail } from './LoopDetail';
import {
  aggregateChangedFiles, buildLoopReport, formatLoopReportMarkdown, formatSignedDelta, isIssueTurn,
} from './report';
import { loopTurns, type LoopRound, type LoopRoundsAnswer } from './rounds';
import type { Criterion, LoopIteration, LoopRecord } from './types';

const t = translator([en as Record<string, string>]);

function makeIter(n: number, at: string, over: Partial<LoopIteration> = {}): LoopIteration {
  return {
    n,
    kind: n === 1 ? 'build' : 'repair',
    runId: `run-${n}`,
    startedAt: at,
    finishedAt: at,
    outcome: 'passed',
    failed: [],
    changedFiles: 1,
    added: 10,
    removed: 2,
    costUsd: 0.2,
    ...over,
  };
}

function makeLoop(over: Partial<LoopRecord> = {}): LoopRecord {
  return {
    id: 'loop-corr-1',
    paneId: 'p1',
    workspaceId: 'w1',
    title: 'Correctness test loop',
    goal: 'Ensure every edge case renders accurately.',
    state: 'failed',
    phase: 'done',
    criteria: [
      {
        id: 'c1',
        text: 'Typecheck',
        check: { kind: 'command', name: 'typecheck', command: 'npm run typecheck' },
        level: 'L1',
        status: 'passed',
        evidence: { level: 'L1', summary: '0 errors', durationMs: 800 },
      },
      {
        id: 'c2',
        text: 'Unit tests',
        check: { kind: 'command', name: 'test', command: 'npm test' },
        level: 'L2',
        status: 'failed',
        evidence: { level: 'L2', summary: '48 passed, 2 failed', durationMs: 2400 },
      },
    ],
    limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [makeIter(1, '2026-12-01T01:00:00Z', { outcome: 'failed', failed: ['c2'] })],
    guard: { protectedFiles: 12, touched: [], testsAtStart: 50, testsNow: 50, skipsAdded: 0, flags: [] },
    costUsd: 0.2,
    startedAt: '2026-12-01T01:00:00Z',
    finishedAt: '2026-12-01T01:05:00Z',
    stopReason: 'sameFailure',
    baseCommit: '1234567890ab',
    ...over,
  };
}

function makeRound(runId: string, over: Partial<LoopRound> = {}): LoopRound {
  return {
    runId,
    asked: 'Fix issue',
    plan: [],
    said: [],
    uses: {},
    helpers: [],
    answer: 'Updated files.',
    base: 'b0',
    tree: 't1',
    files: [],
    more: 0,
    checks: [],
    live: false,
    ...over,
  };
}

describe('loop report correctness edge cases', () => {
  it('preserves guard warnings, skips, and touched protected files in Markdown export even when test counts exist, and keeps Guard KPI aligned with touched files', () => {
    const guardedWithTests = makeLoop({
      guard: {
        protectedFiles: 12,
        touched: ['src/auth.test.ts', 'src/`odd`.test.ts'],
        testsAtStart: 50,
        testsNow: 48,
        skipsAdded: 2,
        flags: ['protectedChanged', 'testsRemoved'],
      },
    });

    const md = formatLoopReportMarkdown(guardedWithTests, null, t, {
      now: Date.parse('2026-12-01T01:05:00Z'),
    });

    // Guard metric bullet must keep BOTH the flag count and the test delta.
    expect(md).toContain(`${t('loop.ui.guard.flagCount', { count: 2 })} (${t('loop.ui.report.metric.testsDelta', { start: 50, now: 48, delta: '−2' })})`);
    // Dedicated Guard Warnings section must list fired flags, added skips, and touched file paths safely.
    expect(md).toContain(`## ${t('loop.ui.guard.title')}`);
    expect(md).toContain(t('loop.ui.guard.protectedChanged'));
    expect(md).toContain(t('loop.ui.guard.testsRemoved'));
    expect(md).toContain(t('loop.ui.guard.skips', { count: 2 }));
    expect(md).toContain('`src/auth.test.ts`');
    expect(md).toContain('``src/`odd`.test.ts``');

    // When `touched` is non-empty even with empty `flags`, Guard KPI must match the Guard Warning card (not green "Clean").
    const touchedOnly = makeLoop({
      guard: {
        protectedFiles: 12,
        touched: ['src/protected.test.ts'],
        testsAtStart: 50,
        testsNow: 50,
        skipsAdded: 0,
        flags: [],
      },
    });
    const report = buildLoopReport(touchedOnly, null, false);
    expect(report.guard.clean).toBe(false);
    expect(report.guard.flagCount).toBe(1);

    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t } as unknown as AppServices;
    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop: touchedOnly })),
    );
    const guardStatStart = html.indexOf('data-testid="loop-stat-guard"');
    const guardStatEnd = html.indexOf('data-testid="loop-criteria"');
    const guardStatHtml = html.slice(guardStatStart, guardStatEnd);
    expect(guardStatHtml).toContain('tone-text-wait');
    expect(guardStatHtml).toContain(t('loop.ui.guard.flagCount', { count: 1 }));
    expect(guardStatHtml).not.toContain(t('loop.ui.guard.clean'));
  });

  it('disables mismatched latestOnly diff spans when an earlier snapshotless turn renamed the file', () => {
    const loop = makeLoop({
      iterations: [
        makeIter(1, '2026-12-01T01:00:00Z'),
        makeIter(2, '2026-12-01T01:02:00Z'),
      ],
    });
    const { turns } = loopTurns(loop);
    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': makeRound('run-1', {
          base: undefined,
          tree: undefined,
          files: [
            { path: 'src/new-del.ts', oldPath: 'src/old-del.ts', status: 'R', added: 2, removed: 1 },
            { path: 'src/new-mod.ts', oldPath: 'src/old-mod.ts', status: 'R', added: 3, removed: 1 },
            { path: 'src/added-then-renamed.ts', status: 'A', added: 15, removed: 0 },
            { path: 'src/plain.ts', status: 'M', added: 4, removed: 2 },
          ],
        }),
        'run-2': makeRound('run-2', {
          base: 't1',
          tree: 't2',
          files: [
            { path: 'src/new-del.ts', status: 'D', added: 0, removed: 20 },
            { path: 'src/new-mod.ts', status: 'M', added: 5, removed: 2 },
            { path: 'src/final-name.ts', oldPath: 'src/added-then-renamed.ts', status: 'R', added: 1, removed: 0 },
            { path: 'src/plain.ts', status: 'M', added: 2, removed: 1 },
          ],
        }),
      },
      live: null,
    };

    const changes = aggregateChangedFiles(turns, rounds);
    const byPath = new Map(changes.uniqueFiles.map((f) => [f.path, f]));

    // Rename (no snapshot) -> Delete (t1..t2): net path is src/old-del.ts, which does not exist in t1..t2.
    expect(byPath.get('src/old-del.ts')).toMatchObject({
      status: 'D',
      oldPath: undefined,
      diffSpan: 'none',
      base: undefined,
      tree: undefined,
    });
    // Rename (no snapshot) -> Modify (t1..t2): net oldPath is src/old-mod.ts, which mismatches t1..t2.
    expect(byPath.get('src/new-mod.ts')).toMatchObject({
      status: 'R',
      oldPath: 'src/old-mod.ts',
      diffSpan: 'none',
      base: undefined,
      tree: undefined,
    });
    // Add (no snapshot) -> Rename (t1..t2): net oldPath is undefined, which mismatches turn 2's rename oldPath.
    expect(byPath.get('src/final-name.ts')).toMatchObject({
      status: 'A',
      oldPath: undefined,
      diffSpan: 'none',
      base: undefined,
      tree: undefined,
    });
    // Control: non-renamed file still safely offers latestOnly diff.
    expect(byPath.get('src/plain.ts')).toMatchObject({
      status: 'M',
      oldPath: undefined,
      diffSpan: 'latestOnly',
      base: 't1',
      tree: 't2',
    });
  });

  it('handles unavailable judge verdicts, optional failed arrays, in-progress flaky retention, non-finite deltas, and split meter percentage clamping', () => {
    // 1. Judge `unavailable` verdict counts as an issue turn, and missing `failed` does not throw.
    const judgeErrorLoop = makeLoop({
      state: 'passed',
      iterations: [
        makeIter(1, '2026-12-01T01:00:00Z', { outcome: 'passed', failed: undefined as unknown as string[] }),
      ],
      judgements: [
        { at: '2026-12-01T01:01:00Z', verdict: 'unavailable', reason: 'judge timed out', costUsd: 0 },
      ],
    });
    const { turns } = loopTurns(judgeErrorLoop);
    expect(isIssueTurn(turns[0]!)).toBe(true);
    expect(buildLoopReport(judgeErrorLoop, null, false).issueTurnCount).toBe(1);

    // 2. While iteration 2 is still running, flaky tags from completed iteration 1 remain visible,
    //    and clear once iteration 2 completes cleanly.
    const runningRepair = makeLoop({
      state: 'running',
      phase: 'repair',
      iterations: [
        makeIter(1, '2026-12-01T01:00:00Z', { outcome: 'failed', failed: ['c2'], flaky: ['c1'] }),
        makeIter(2, '2026-12-01T01:03:00Z', { outcome: 'running', finishedAt: null, failed: [], flaky: [] }),
      ],
    });
    expect(buildLoopReport(runningRepair, null, false).flakyCriteriaIds.has('c1')).toBe(true);

    const finishedClean = makeLoop({
      state: 'passed',
      iterations: [
        makeIter(1, '2026-12-01T01:00:00Z', { outcome: 'failed', failed: ['c2'], flaky: ['c1'] }),
        makeIter(2, '2026-12-01T01:03:00Z', { outcome: 'passed', failed: [], flaky: [] }),
      ],
    });
    expect(buildLoopReport(finishedClean, null, false).flakyCriteriaIds.has('c1')).toBe(false);

    // 3. Non-finite deltas never format as "+Infinity" or "−Infinity".
    expect(formatSignedDelta(Number.NaN)).toBe('0');
    expect(formatSignedDelta(Number.POSITIVE_INFINITY)).toBe('0');
    expect(formatSignedDelta(Number.NEGATIVE_INFINITY)).toBe('0');

    // 4. Split criteria meter widths never sum past 100% (e.g., 1/200 passed + 199/200 failed -> 1% + 99%, not 1% + 100%).
    const manyCriteria: Criterion[] = Array.from({ length: 200 }, (_, i) => ({
      id: `c-${i}`,
      text: `Check ${i}`,
      check: { kind: 'command', name: `c-${i}`, command: 'true' },
      level: 'L1',
      status: i === 0 ? 'passed' : 'failed',
    }));
    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t } as unknown as AppServices;
    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop: makeLoop({ criteria: manyCriteria }) })),
    );
    const statStart = html.indexOf('data-testid="loop-stat-criteria"');
    const statEnd = html.indexOf('data-testid="loop-stat-changes"');
    const statHtml = html.slice(statStart, statEnd);
    const widths = [...statHtml.matchAll(/width:(\d+)%/g)].map((m) => Number(m[1]));
    expect(widths).toEqual([1, 99]);
    expect(widths.reduce((a, b) => a + b, 0)).toBeLessThanOrEqual(100);
  });
});
