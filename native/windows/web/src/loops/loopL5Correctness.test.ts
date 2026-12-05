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

  it('reaches L5 only when deciding criteria passed and latest judgement is met', () => {
    const report = buildLoopReport(makeL5Loop('met', 'L5'), null, false);
    expect(report.l5Verified).toBe(true);
    expect(report.reachedLevel).toBe('L5');
  });
});
