// @vitest-environment jsdom
// What a loop's buttons send: its own computer's merge and 폐기, and a connected computer's verbs, each once.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import type { AppSnapshot } from '../store/models';
import { Store } from '../store/store';
import { LoopDetail } from './LoopDetail';
import { RemoteLoopDetail } from './RemoteLoopDetail';
import type { LoopRecord, RemoteLoopGroup } from './types';

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
let root: ReturnType<typeof createRoot>;

const loop = (over: Partial<LoopRecord> = {}): LoopRecord => ({
  id: 'l1', paneId: 'p1', workspaceId: 'w1', title: 't', goal: 'g', state: 'passed', phase: 'verify', bot: 'bot',
  criteria: [], criteriaHash: '', limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
  iterations: [{ n: 1, kind: 'build', runId: 'run-1', startedAt: '2026-12-12T00:00:00Z', finishedAt: '2026-12-12T00:04:00Z', outcome: 'passed', failed: [], changedFiles: 3, added: 1, removed: 0, costUsd: 0 }],
  guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
  costUsd: 0, startedAt: '2026-12-12T00:00:00Z', finishedAt: '2026-12-12T00:05:00Z', stopReason: null, baseCommit: 'a1',
  ...over,
} as LoopRecord);
const group = { connectionId: 'c1', hostName: 'studio', live: true, enabled: true, loops: [] } as unknown as RemoteLoopGroup;

const store = new Store();
store.dispatch({
  kind: 'snapshot',
  snapshot: { workspaces: [{ id: 'w1', name: 'repo', path: '/repo' }], sessions: [{ id: 'p1', status: 'idle', title: 'bot', logs: [] }] } as unknown as AppSnapshot,
});

const draw = (element: React.ReactElement) => act(async () => root.render(createElement(ServicesContext.Provider,
  { value: { bridge: { call }, store, t: (key: string) => key } as unknown as AppServices }, element)));
const find = (id: string) => host.querySelector<HTMLButtonElement>(`[data-testid="${id}"]`)!;
const press = (id: string) => act(async () => find(id).click());
const sent = (...methods: string[]) => call.mock.calls.filter(([method]) => methods.includes(method));

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  call.mockReset().mockImplementation((method) => Promise.resolve(
    method === 'paneWorktreeStatus' ? { known: true, ahead: 2, behind: 0, changed: 0, busy: false, conflict: false } : null));
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  vi.unstubAllGlobals();
});

it('merges the loop with 병합, and only completes it with 폐기, which the host asks about', async () => {
  const ends = ['loopMerge', 'loopComplete', 'loopDelete'];
  await draw(createElement(LoopDetail, { loop: loop() }));
  await press('loop-merge');
  expect(sent(...ends)).toEqual([['loopMerge', { id: 'l1' }]]);
  call.mockClear();
  await press('loop-discard');
  expect(sent(...ends)).toEqual([['loopComplete', { id: 'l1' }]]);
});

it.each([['passed', 'merge'], ['passed', 'forget'], ['running', 'pause'], ['running', 'stop'], ['paused', 'resume']] as const)(
  'steers a connected computer\'s %s loop with %s', async (state, verb) => {
    await draw(createElement(RemoteLoopDetail, { loop: loop({ state }), group }));
    await press('remote-loop-' + verb);
    expect(sent('remoteLoopAction')).toEqual([['remoteLoopAction', { connectionId: 'c1', id: 'l1', verb }]]);
  });

it('sends a connected computer one verb at a time', async () => {
  let done = (_: unknown) => {};
  await draw(createElement(RemoteLoopDetail, { loop: loop({ state: 'running' }), group }));
  call.mockImplementation(() => new Promise((resolve) => { done = resolve; }));
  await press('remote-loop-pause');
  await press('remote-loop-stop');
  expect(sent('remoteLoopAction').map(([, args]) => args!.verb)).toEqual(['pause']);
  await act(async () => done(null));
  expect(find('remote-loop-stop').disabled).toBe(false);
});
