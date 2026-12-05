import { resetLanguage, t } from '@/lib/i18n';
import { loopContinues, loopGroup, mergeStepActive, parseLoop, rowChip } from '@/lib/loops';

// Host JSON of a passed bot loop whose merge step (MC-248) is resolving a conflict.
const raw = {
  id: 'l1',
  paneId: 'p1',
  workspaceId: 'ws-1',
  title: 'Fix',
  goal: 'Fix',
  state: 'passed',
  phase: 'build',
  bot: 'bot',
  criteria: [],
  limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
  iterations: [
    { n: 1, kind: 'build', startedAt: '2026-12-06T00:00:00Z', finishedAt: '2026-12-06T00:01:00Z', outcome: 'passed', failed: [], changedFiles: 2, added: 3, removed: 1, costUsd: 0.1 },
  ],
  guard: { flags: [], touched: [] },
  costUsd: 0.1,
  paneOpen: true,
  mergeStep: { stage: 'resolving', attempt: 1, startedAt: '2026-12-06T00:02:00Z', failed: ['c1'] },
};

describe('MC-248/249 parity on the phone', () => {
  beforeEach(() => resetLanguage());

  it('keeps the merge step and shows the desktop chip while it runs', () => {
    const loop = parseLoop(raw)!;
    expect(loop.mergeStep).toEqual({ stage: 'resolving', attempt: 1, startedAt: '2026-12-06T00:02:00Z', failed: ['c1'] });
    expect(mergeStepActive(loop)).toBe(true);
    expect(rowChip(loop, true, t)).toEqual({ label: t('loop.ui.merge.chip'), tone: 'run' });
  });

  it('a stuck step is not active and falls back to waiting for the merge', () => {
    const loop = parseLoop({ ...raw, mergeStep: { stage: 'stuck', attempt: 3, startedAt: 'x', note: 'conflict' } })!;
    expect(mergeStepActive(loop)).toBe(false);
    expect(rowChip(loop, true, t).label).toBe(t('loop.ui.state.mergeWaiting'));
  });

  it('drops a merge step with an unknown stage', () => {
    expect(parseLoop({ ...raw, mergeStep: { stage: 'exploding', attempt: 1, startedAt: 'x' } })!.mergeStep).toBeUndefined();
  });

  it('puts a completed loop in the 완료 group, and it never continues', () => {
    const loop = parseLoop({ ...raw, state: 'stopped', stopReason: 'person', bot: undefined, mergeStep: undefined, completedAt: '2026-12-06T01:00:00Z' })!;
    expect(loop.completedAt).toBe('2026-12-06T01:00:00Z');
    expect(loopGroup(loop)).toBe('completed');
    expect(loopContinues(loop, true)).toBe(false);
    expect(loopContinues({ ...loop, completedAt: undefined }, true)).toBe(true);
    expect(loopGroup({ ...loop, completedAt: undefined })).toBe('finished');
  });
});
