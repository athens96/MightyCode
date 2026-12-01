import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { Bridge } from '../bridge/bridge';
import { devHost } from '../bridge/devHost';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { LoopDetail } from './LoopDetail';
import { LoopRoundCard } from './LoopRoundCard';
import { loopTurns } from './rounds';
import type { LoopRecord } from './types';

const t = translator([{
  'loop.ui.state.passed': 'Passed',
  'loop.ui.state.running': 'Running',
  'loop.ui.stop.passed': 'All criteria passed',
  'loop.ui.stat.iterations': 'Iterations',
  'loop.ui.stat.cost': 'Cost',
  'loop.ui.stat.elapsed': 'Elapsed',
  'loop.ui.stat.guard': 'Guard',
  'loop.ui.guard.clean': 'Clean',
  'loop.ui.guard.unavailable': 'Off (SSH)',
  'loop.ui.guard.unavailableNoGit': 'Off (no git)',
  'loop.ui.criteria.label': 'Checks',
  'loop.ui.duration.minutes': '{n}m',
  'loop.ui.action.forget': 'Forget',
  'loop.ui.action.closeDetail': 'Close',
  'loop.ui.action.viewInPane': 'View in pane',
  'loop.ui.iterationNumber': 'Iteration {n}',
  'loop.ui.kind.build': 'Build',
  'loop.ui.outcome.passed': 'Passed',
  'loop.ui.judge.title': 'Independent judgement',
  'loop.ui.judge.unavailable': 'No judgement',
  'loop.ui.round.open': 'Show details',
  'loop.ui.round.close': 'Fold',
  'loop.ui.round.why': 'Why',
  'loop.ui.round.why.goal': 'The goal, built for the first time.',
  'loop.ui.round.none': 'Nothing recorded.',
  'loop.ui.round.judgeUnavailable': 'No judgement: {reason}',
  'loop.ui.timeline.started': 'Started {at}',
}]);

function services(): AppServices {
  return {
    t,
    bridge: new Bridge(devHost()),
    store: new Store(),
  };
}

function sshLoop(overrides: Partial<LoopRecord> = {}): LoopRecord {
  return {
    id: 'loop-ssh-1',
    paneId: 'pane-ssh-1',
    workspaceId: 'ws-ssh-1',
    title: 'Fix remote test',
    goal: 'Fix remote test over SSH',
    state: 'passed',
    phase: 'done',
    criteria: [{
      id: 'c1',
      text: 'cargo test',
      check: { kind: 'command', name: 'test', command: 'cargo test' },
      level: 'L2',
      status: 'passed',
      evidence: { level: 'L2', summary: 'Passed · 1.2s', durationMs: 1200 },
    }],
    limits: { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 },
    iterations: [{
      n: 1,
      kind: 'build',
      runId: 'run-1',
      startedAt: '2026-12-01T10:00:00Z',
      finishedAt: '2026-12-01T10:01:00Z',
      outcome: 'passed',
      failed: [],
      changedFiles: 1,
      added: 5,
      removed: 1,
      costUsd: 0.12,
    }],
    guard: {
      protectedFiles: 8,
      touched: [],
      testsAtStart: 12,
      testsNow: 13,
      skipsAdded: 0,
      flags: [],
      unavailable: false,
    },
    costUsd: 0.12,
    startedAt: '2026-12-01T10:00:00Z',
    finishedAt: '2026-12-01T10:01:00Z',
    stopReason: 'passed',
    judge: 'auto',
    judgements: [{
      at: '2026-12-01T10:01:00Z',
      verdict: 'unavailable',
      reason: 'The remote repository copy is too large (over 32 MB) for independent judgement.',
      costUsd: 0,
    }],
    ...overrides,
  };
}

describe('MC-157: SSH loop guard & judge unavailable visibility', () => {
  it('shows unavailable judgement reason prominently in LoopDetail even before opening rounds', () => {
    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services() }, createElement(LoopDetail, { loop: sshLoop() })),
    );
    expect(html).toContain('data-testid="loop-judge-unavailable"');
    expect(html).toContain('The remote repository copy is too large (over 32 MB) for independent judgement.');
    expect(html).toContain('data-testid="loop-guard-summary">Clean<');
  });

  it('shows unavailable judgement reason chip on a collapsed LoopRoundCard', () => {
    const loop = sshLoop();
    const { turns } = loopTurns(loop);
    const html = renderToStaticMarkup(
      createElement(
        ServicesContext.Provider,
        { value: services() },
        createElement(LoopRoundCard, {
          loop,
          turn: turns[0]!,
          why: 'The goal, built for the first time.',
          round: null,
          open: false,
          now: Date.parse('2026-12-01T10:02:00Z'),
          onToggle: () => {},
          onReveal: () => {},
        }),
      ),
    );
    expect(html).toContain('data-testid="loop-round-judge-unavailable"');
    expect(html).toContain('No judgement: The remote repository copy is too large (over 32 MB) for independent judgement.');
  });
});
