import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import en from '@locales/en.json';
import loopDetailSource from './LoopDetail.tsx?raw';
import { LoopDetail } from './LoopDetail';
import type { LoopRound, LoopRoundsAnswer } from './rounds';
import type { LoopRecord } from './types';

const t = translator([en as Record<string, string>]);

function makeLoop(over: Partial<LoopRecord> = {}): LoopRecord {
  return {
    id: 'loop-ux-1',
    paneId: 'p1',
    workspaceId: 'w1',
    title: 'UX test loop',
    goal: 'Make loop reports effortless to scan.',
    state: 'failed',
    phase: 'done',
    criteria: [
      { id: 'c-pass-a', text: 'Passed check A', check: { kind: 'command', command: 'npm run lint' }, level: 'L1', status: 'passed' },
      { id: 'c-pend-b', text: 'Pending check B', check: { kind: 'command', command: 'npm run e2e' }, level: 'L3', status: 'pending' },
      { id: 'c-fail-c', text: 'Failed check C', check: { kind: 'command', command: 'npm test' }, level: 'L2', status: 'failed', evidence: { level: 'L2', summary: '2 tests failed' } },
      { id: 'c-pass-d', text: 'Passed check D', check: { kind: 'command', command: 'npm run build' }, level: 'L1', status: 'passed' },
    ],
    limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      {
        n: 1,
        kind: 'build',
        runId: 'run-1',
        startedAt: '2026-12-01T01:00:00Z',
        finishedAt: '2026-12-01T01:05:00Z',
        outcome: 'failed',
        failed: ['c-fail-c'],
        changedFiles: 1,
        added: 12,
        removed: 3,
        costUsd: 0.25,
      },
    ],
    guard: { protectedFiles: 10, touched: [], testsAtStart: 50, testsNow: 50, skipsAdded: 0, flags: [] },
    costUsd: 0.25,
    startedAt: '2026-12-01T01:00:00Z',
    finishedAt: '2026-12-01T01:05:00Z',
    stopReason: 'sameFailure',
    baseCommit: 'abcdef123456',
    ...over,
  };
}

function makeRound(runId: string, over: Partial<LoopRound> = {}): LoopRound {
  return {
    runId,
    asked: 'Fix it',
    plan: [],
    said: [],
    uses: {},
    helpers: [],
    answer: 'Updated files.',
    base: 'b0',
    tree: 't1',
    files: [{ path: 'src/report.ts', status: 'M', added: 12, removed: 3 }],
    more: 0,
    checks: [],
    live: false,
    ...over,
  };
}

function renderDetail(loop: LoopRecord, rounds: LoopRoundsAnswer | null = null): string {
  const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t } as unknown as AppServices;
  return renderToStaticMarkup(
    createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop, initialRounds: rounds })),
  );
}

describe('loop report UX & accessibility', () => {
  it('surfaces failed and pending criteria before passed checks and omits an empty criteria scorecard', () => {
    const html = renderDetail(makeLoop());
    const cardStart = html.indexOf('data-testid="loop-criteria"');
    const cardEnd = html.indexOf('</section>', cardStart);
    const cardHtml = html.slice(cardStart, cardEnd);

    const idxFailC = cardHtml.indexOf('Failed check C');
    const idxPendB = cardHtml.indexOf('Pending check B');
    const idxPassA = cardHtml.indexOf('Passed check A');
    const idxPassD = cardHtml.indexOf('Passed check D');

    expect(idxFailC).toBeGreaterThan(-1);
    expect(idxFailC).toBeLessThan(idxPendB);
    expect(idxPendB).toBeLessThan(idxPassA);
    // Relative order among passed checks is preserved.
    expect(idxPassA).toBeLessThan(idxPassD);

    // No empty criteria scorecard when there are zero criteria and no new-test requirement.
    const emptyHtml = renderDetail(makeLoop({ criteria: [], requireNewTest: false }));
    expect(emptyHtml).not.toContain('data-testid="loop-criteria"');
  });

  it('clamps long multi-line judge verdicts with an expand toggle and exposes full kept-improvement notes via title tooltips', () => {
    const longVerdict = [
      'Line 1: Overall design is solid.',
      'Line 2: Criteria checks all pass.',
      'Line 3: Found one missing edge case.',
      'Line 4: Checked report aggregation.',
      'Line 5: Checked failure headlines.',
      'Line 6: Checked diff span behavior.',
      'Line 7: Please address item 3.',
    ].join('\n');
    const noteText = 'Hardened clipboard export through host redaction and prevented Markdown code-span breakout.';

    const html = renderDetail(
      makeLoop({
        state: 'passed',
        judgements: [{ at: '2026-12-01T01:04:00Z', verdict: 'met', reason: longVerdict, agent: 'codex', costUsd: 0.1 }],
        improvements: [
          { round: 1, lens: 'security', runId: 'imp-1', startedAt: '2026-12-01T01:05:00Z', outcome: 'kept', changedFiles: 1, added: 5, removed: 1, costUsd: 0.05 },
        ],
      }),
      {
        rounds: {
          'run-1': makeRound('run-1'),
          'imp-1': makeRound('imp-1', { answer: noteText }),
        },
        live: null,
      },
    );

    const judgeStart = html.indexOf('data-testid="loop-report-judge"');
    const lensesStart = html.indexOf('data-testid="loop-report-lenses"');
    const judgeHtml = html.slice(judgeStart, lensesStart);
    expect(judgeHtml).toContain('loop-round-answer-cut');
    expect(judgeHtml).toContain('data-testid="loop-judge-toggle"');
    expect(judgeHtml).toContain('aria-expanded="false"');

    // Kept improvement note carries a full title tooltip for clipped text.
    expect(html).toContain(`class="loop-lens-note-text" title="${noteText}"`);

    // Short 1-line judge verdict does not clutter the card with an unnecessary expand toggle.
    const shortHtml = renderDetail(
      makeLoop({
        state: 'passed',
        judgements: [{ at: '2026-12-01T01:04:00Z', verdict: 'met', reason: 'Looks good.', agent: 'codex', costUsd: 0.1 }],
      }),
    );
    expect(shortHtml).not.toContain('data-testid="loop-judge-toggle"');
  });

  it('omits misleading Show-diff tooltips and aria-expanded on disabled snapshotless file rows, announces copy feedback, and respects reduced motion', () => {
    const showDiffText = t('graph.rollUp.showDiff');

    // Snapshotless file: disabled, no aria-expanded, no misleading "Show diff" tooltip.
    const unreadableHtml = renderDetail(
      makeLoop(),
      {
        rounds: {
          'run-1': makeRound('run-1', { base: undefined, tree: undefined }),
        },
        live: null,
      },
    );
    const aggButtonMatch = unreadableHtml.match(/<button[^>]*data-testid="loop-report-file"[^>]*>/);
    expect(aggButtonMatch?.[0]).toContain('disabled=""');
    expect(aggButtonMatch?.[0]).not.toContain('aria-expanded=');
    expect(aggButtonMatch?.[0]).not.toContain(showDiffText);

    const roundButtonMatch = unreadableHtml.match(/<button[^>]*data-testid="loop-round-file"[^>]*>/);
    expect(roundButtonMatch?.[0]).toContain('disabled=""');
    expect(roundButtonMatch?.[0]).not.toContain('aria-expanded=');
    expect(roundButtonMatch?.[0]).not.toContain(showDiffText);

    // Readable file: enabled, has aria-expanded="false" and "Show diff" tooltip.
    const readableHtml = renderDetail(makeLoop(), { rounds: { 'run-1': makeRound('run-1') }, live: null });
    const readableAggBtn = readableHtml.match(/<button[^>]*data-testid="loop-report-file"[^>]*>/);
    expect(readableAggBtn?.[0]).not.toContain('disabled=""');
    expect(readableAggBtn?.[0]).toContain('aria-expanded="false"');
    expect(readableAggBtn?.[0]).toContain(showDiffText);

    // Copy button announces feedback politely, disables while copying, and jumpTo respects OS reduced-motion preferences.
    expect(readableHtml).toContain('aria-live="polite"');
    expect(loopDetailSource).toContain('reducesMotion()');
    expect(loopDetailSource).toContain('disabled={copying}');
  });
});
