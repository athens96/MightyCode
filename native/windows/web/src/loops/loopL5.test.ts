// v0.7.1: L5 independent-verification evidence rung in loop report model, UI summary, and Markdown export.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { buildLoopReport, formatLoopReportMarkdown } from './report';
import { LoopOutcomeSummary } from './LoopReportSummary';
import type { LoopRecord } from './types';

const t = translator([en as Record<string, string>]);

function renderOutcome(loop: LoopRecord): string {
  const report = buildLoopReport(loop, null, false);
  const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t } as unknown as AppServices;
  return renderToStaticMarkup(
    createElement(
      ServicesContext.Provider,
      { value: services },
      createElement(LoopOutcomeSummary, { loop, report, onJumpToTurn: () => {} }),
    ),
  );
}

function makeLoop(verdict: 'met' | 'notMet' | 'unavailable' | null): LoopRecord {
  return {
    id: 'loop-l5-1',
    paneId: 'pane-1',
    workspaceId: 'ws-1',
    title: 'Harden auth boundary',
    goal: 'Harden auth boundary',
    state: verdict === 'met' ? 'passed' : 'running',
    phase: verdict === 'met' ? 'done' : 'judge',
    criteria: [
      {
        id: 'c1',
        text: 'Security checks pass',
        check: { kind: 'command', name: 'test', command: 'cargo test' },
        level: 'L5',
        status: 'passed',
        evidence: { level: verdict === 'met' ? 'L5' : 'L2', summary: 'All passed', durationMs: 900 },
      },
    ],
    limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      { n: 1, kind: 'build', runId: 'r1', startedAt: '2026-12-05T05:00:00Z', finishedAt: '2026-12-05T05:02:00Z', outcome: 'passed', failed: [], changedFiles: 2, added: 30, removed: 5, costUsd: 0.2 },
    ],
    guard: { protectedFiles: 10, touched: [], testsAtStart: 10, testsNow: 12, skipsAdded: 0, flags: [] },
    costUsd: 0.25,
    activeMinutes: 2,
    pausing: false,
    startedAt: '2026-12-05T05:00:00Z',
    finishedAt: verdict === 'met' ? '2026-12-05T05:02:00Z' : null,
    judge: 'auto',
    judgements: verdict
      ? [{ at: '2026-12-05T05:02:00Z', verdict, reason: 'Verified against diff and tests.', agent: 'codex', model: 'gpt-5', costUsd: 0.05 }]
      : [],
  };
}

describe('v0.7.1 loop L5 independent verification', () => {
  it('marks report as L5 verified and renders the L5 badge and Markdown [L5] tag when judge verdict is met', () => {
    const loop = makeLoop('met');
    const report = buildLoopReport(loop, null, false);
    expect(report.l5Verified).toBe(true);
    expect(report.reachedLevel).toBe('L5');

    const html = renderOutcome(loop);
    expect(html).toContain('data-testid="loop-judge-l5-badge"');
    expect(html).toContain('L5 verified');

    const md = formatLoopReportMarkdown(loop, null, t);
    expect(md).toContain('[L5]');
  });

  it('does not claim L5 verified when judge verdict is notMet, unavailable, or missing', () => {
    for (const verdict of ['notMet', 'unavailable', null] as const) {
      const loop = makeLoop(verdict);
      const report = buildLoopReport(loop, null, false);
      expect(report.l5Verified).toBe(false);
      expect(report.reachedLevel).toBe('L2');

      const html = renderOutcome(loop);
      expect(html).not.toContain('data-testid="loop-judge-l5-badge"');
    }
  });
});
