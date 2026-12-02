import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { Bridge } from '../bridge/bridge';
import { devHost } from '../bridge/devHost';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { LoopDetail } from './LoopDetail';
import type { LoopRecord } from './types';

const t = translator([{
  'loop.ui.state.running': 'Running',
  'loop.ui.phase.verify': 'Verifying',
  'loop.ui.stat.iterations': 'Iterations',
  'loop.ui.stat.cost': 'Cost',
  'loop.ui.stat.elapsed': 'Elapsed',
  'loop.ui.stat.guard': 'Guard',
  'loop.ui.guard.clean': 'Clean',
  'loop.ui.criteria.label': 'Checks',
  'loop.ui.duration.minutes': '{n}m',
  'loop.ui.action.pause': 'Pause',
  'loop.ui.action.stop': 'Stop',
  'loop.ui.action.closeDetail': 'Close',
  'loop.ui.timeline.empty': 'No turns yet.',
}]);

function services(): AppServices {
  return {
    t,
    bridge: new Bridge(devHost()),
    store: new Store(),
  };
}

describe('MC-156 UX: inline checklist evidence on LoopDetail chips', () => {
  it('shows checklist plan status inline on desktop criterion chips in the report criteria table', () => {
    const loop: LoopRecord = {
      id: 'loop-cl-ux',
      paneId: 'pane-1',
      workspaceId: 'ws-1',
      title: 'Checklist UX check',
      goal: 'Surface plan progress inline',
      state: 'running',
      phase: 'verify',
      criteria: [
        {
          id: 'c1',
          text: 'Unit tests',
          check: { kind: 'command', name: 'test', command: 'npm test' },
          level: 'L2',
          status: 'passed',
          evidence: { level: 'L2', summary: 'Passed · 1.2s', durationMs: 1200 },
        },
        {
          id: 'c2',
          text: 'Update release notes',
          check: { kind: 'checklist' },
          level: 'L1',
          status: 'pending',
          evidence: { level: 'L1', summary: 'In progress in the plan', durationMs: 0 },
        },
        {
          id: 'c3',
          text: 'Update contract docs',
          check: { kind: 'checklist' },
          level: 'L1',
          status: 'passed',
          evidence: { level: 'L1', summary: 'Marked done in the plan', durationMs: 0 },
        },
        {
          id: 'c4',
          text: 'Unmentioned task',
          check: { kind: 'checklist' },
          level: 'L1',
          status: 'pending',
          evidence: null,
        },
      ],
      limits: { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 },
      iterations: [],
      guard: {
        protectedFiles: 4,
        touched: [],
        testsAtStart: 10,
        testsNow: 10,
        skipsAdded: 0,
        flags: [],
      },
      costUsd: 0.05,
      startedAt: '2026-12-01T10:00:00Z',
    };

    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services() }, createElement(LoopDetail, { loop })),
    );

    // MC-192: the report's criteria table gives every row its evidence column; a checklist row says where the plan stands.
    expect(html).toContain('<span class="loop-criterion-evidence status-pending" title="In progress in the plan">In progress in the plan</span>');
    expect(html).toContain('<span class="loop-criterion-evidence status-passed" title="Marked done in the plan">Marked done in the plan</span>');
    expect(html).toContain('Unmentioned task');
    // A checklist item the plan does not mention yet has no evidence to show.
    const unmentioned = html.slice(html.indexOf('Unmentioned task'));
    expect(unmentioned.slice(0, unmentioned.indexOf('</li>'))).not.toContain('loop-criterion-evidence');
  });
});
