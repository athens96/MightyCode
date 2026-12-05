// Correctness regression tests for v0.7.1 L5 report level capping when independent verification has not passed.
import { describe, expect, it } from 'vitest';
import { buildLoopReport } from './report';
import type { LoopRecord } from './types';

function makeL5Loop(
  verdict: 'met' | 'notMet' | 'unavailable' | 'withheld' | null,
  evidenceLevel: 'L5' | 'L4' | null,
): LoopRecord {
  return {
    id: 'loop-l5-corr',
    paneId: 'pane-1',
    workspaceId: 'ws-1',
    title: 'Verify security boundary',
    goal: 'Verify security boundary',
    state: verdict === 'met' ? 'passed' : 'paused',
    phase: verdict === 'met' ? 'done' : 'judge',
    criteria: [
      {
        id: 'c1',
        text: 'Security suite passes',
        check: { kind: 'command', name: 'test', command: 'cargo test' },
        level: 'L5',
        status: 'passed',
        evidence: evidenceLevel ? { level: evidenceLevel, summary: 'passed', durationMs: 400 } : null,
      },
    ],
    limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      { n: 1, kind: 'build', runId: 'r1', startedAt: '2026-12-05T07:00:00Z', finishedAt: '2026-12-05T07:01:00Z', outcome: 'passed', failed: [], changedFiles: 1, added: 5, removed: 1, costUsd: 0.1 },
    ],
    guard: { protectedFiles: 5, touched: [], testsAtStart: 5, testsNow: 6, skipsAdded: 0, flags: [] },
    costUsd: 0.12,
    activeMinutes: 1,
    pausing: false,
    startedAt: '2026-12-05T07:00:00Z',
    finishedAt: verdict === 'met' ? '2026-12-05T07:01:00Z' : null,
    judge: 'auto',
    judgements: verdict
      ? [{ at: '2026-12-05T07:01:00Z', verdict, reason: 'result', agent: 'codex', model: 'gpt-5', costUsd: 0.02 }]
      : [],
  };
}

describe('v0.7.1 L5 report level correctness', () => {
  it('caps reachedLevel at L4 when an L5 criterion has no passing independent verdict', () => {
    for (const verdict of ['notMet', 'unavailable', 'withheld', null] as const) {
      for (const evLevel of ['L5', 'L4', null] as const) {
        const report = buildLoopReport(makeL5Loop(verdict, evLevel), null, false);
        expect(report.l5Verified).toBe(false);
        expect(report.reachedLevel).toBe('L4');
      }
    }
  });

  it('does not report L5 when the loop refused the met because the files changed while it was judged', () => {
    // The judge said met three times, but the files changed under each judgement: the loop refused every met and paused, so the
    // criterion's evidence stayed at what its check proved (L4).
    const refused: LoopRecord = {
      ...makeL5Loop('met', 'L4'),
      state: 'paused',
      phase: 'judge',
      pauseReason: 'filesChanged',
      finishedAt: null,
      judgements: [1, 2, 3].map((n) => ({
        at: `2026-12-05T07:0${n}:00Z`, verdict: 'met' as const, reason: 'looks fine', agent: 'codex', model: null, costUsd: 0,
      })),
    };
    const report = buildLoopReport(refused, null, false);
    expect(report.l5Verified).toBe(false);
    expect(report.reachedLevel).toBe('L4');

    // A loop without L5 criteria has no evidence mark: only a loop that passed accepted its met.
    const l4Criterion = { ...refused.criteria[0]!, level: 'L4' as const };
    const l4Refused = buildLoopReport({ ...refused, criteria: [l4Criterion] }, null, false);
    expect(l4Refused.l5Verified).toBe(false);
    expect(l4Refused.reachedLevel).toBe('L4');
    const l4Passed = buildLoopReport(
      { ...refused, criteria: [l4Criterion], state: 'passed', phase: 'done', pauseReason: undefined },
      null,
      false,
    );
    expect(l4Passed.l5Verified).toBe(true);
    expect(l4Passed.reachedLevel).toBe('L5');
  });

  it('reaches L5 only when deciding criteria passed and latest judgement is met', () => {
    const report = buildLoopReport(makeL5Loop('met', 'L5'), null, false);
    expect(report.l5Verified).toBe(true);
    expect(report.reachedLevel).toBe('L5');
  });
});
