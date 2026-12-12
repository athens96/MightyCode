// @vitest-environment jsdom
// MC-352: after the bot resolved a conflict the report kept an old worktree status (busy, or the conflict), and the merge stayed held
// back until the app restarted. The report reads the status again as the merge step moves on, and every 20 s while it waits to merge.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { LoopDetail } from './LoopDetail';
import type { LoopRecord } from './types';

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: unknown) => Promise<unknown>>();
const state = { snapshot: { sessions: [{ id: 'p1', status: 'idle', title: 'bot' }], workspaces: [{ id: 'w1', name: 'repo' }] } };
const services = {
  bridge: { call },
  store: { getState: () => state, subscribe: () => () => {} },
  t: (key: string) => key,
} as unknown as AppServices;
let root: ReturnType<typeof createRoot>;

const loop = (over: Partial<LoopRecord> = {}): LoopRecord => ({
  id: 'loop-1', paneId: 'p1', workspaceId: 'w1', title: 't', goal: 'g', state: 'passed', phase: 'verify', bot: 'bot',
  criteria: [], criteriaHash: '', limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
  iterations: [{ n: 1, kind: 'build', runId: 'run-1', startedAt: '2026-12-12T00:00:00Z', finishedAt: '2026-12-12T00:04:00Z', outcome: 'passed', failed: [], changedFiles: 3, added: 1, removed: 0, costUsd: 0 }],
  guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
  costUsd: 0, startedAt: '2026-12-12T00:00:00Z', finishedAt: '2026-12-12T00:05:00Z', stopReason: null, baseCommit: 'a1',
  ...over,
} as LoopRecord);

const reads = () => call.mock.calls.filter(([method]) => method === 'paneWorktreeStatus').length;
const draw = async (record: LoopRecord) => {
  await act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop: record }))));
};

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  root = createRoot(host);
  call.mockReset();
  call.mockImplementation((method) => Promise.resolve(method === 'paneWorktreeStatus'
    ? { known: true, ahead: 2, behind: 0, changed: 0, busy: false, conflict: false }
    : null));
});
afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('reads the worktree again as the merge step moves on and while the report waits to merge', async () => {
  const step = (stage: 'resolving' | 'checking' | 'stuck') => ({ stage, attempt: 1, startedAt: '2026-12-12T00:06:00Z' });
  await draw(loop({ mergeStep: step('resolving') }));
  expect(reads()).toBe(1);
  await draw(loop({ mergeStep: step('checking') }));
  expect(reads()).toBe(2);
  await draw(loop({ mergeStep: step('stuck') }));
  expect(reads()).toBe(3);
  await act(async () => { await vi.advanceTimersByTimeAsync(20_000); });
  expect(reads()).toBe(4);
});

it('shows the criteria being checked again during the merge step of a passed loop', async () => {
  await draw(loop({
    criteria: [{ id: 'c1', text: '테스트', check: { kind: 'command', name: 'test', command: 'npm test' }, level: 'L2', status: 'passed', evidence: null }],
    mergeStep: { stage: 'checking', attempt: 1, startedAt: '2026-12-12T00:06:00Z' },
    progress: { step: 'check', since: '2026-12-12T00:06:00Z', checks: [{ id: 'c1', state: 'running' }] },
  } as Partial<LoopRecord>));
  expect(host.querySelector('[data-testid="loop-progress"]')).not.toBeNull();
  expect(host.querySelector('[data-testid="loop-progress-check"]')?.textContent).toContain('loop.ui.progress.state.running');
});
