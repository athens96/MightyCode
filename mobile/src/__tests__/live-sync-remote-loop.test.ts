/**
 * MC-293 on the phone (0.7.7 review): `GET /m1/loops` also lists the loops of computers the host is connected to (`readOnly`, `computer`). The live progress sync
 * reads the same list.
 */
jest.mock('react-native-notify-kit', () => ({
  __esModule: true,
  default: {},
  AndroidImportance: { MIN: 1, LOW: 2, DEFAULT: 3, HIGH: 4 },
  AndroidVisibility: { PRIVATE: 0, PUBLIC: 1, SECRET: -1 },
  EventType: { DISMISSED: 0, PRESS: 1, ACTION_PRESS: 2 },
}));

jest.mock('react-native', () => ({
  TurboModuleRegistry: { get: () => null },
  Platform: { OS: 'android', Version: 35 },
  AppState: { currentState: 'active', addEventListener: jest.fn(() => ({ remove: jest.fn() })) },
}));

import { parseLoops } from '@/lib/loops';
import type { LiveProgressSpec } from '@/lib/push/live-progress';
import { createLiveProgressSync } from '@/lib/push/live-sync';

it('a connected computer\'s loop, listed to view only, gets a live progress card named with the computer it runs on', async () => {
  // What src-tauri/src/mirror.rs `phone_remote_loops` appends to the host's own loops.
  const answer = parseLoops({
    protocol: 1,
    enabled: true,
    loops: [
      {
        id: 'remote:conn-1:far-1',
        paneId: 'pane-on-studio-pc',
        workspaceId: 'ws-on-studio-pc',
        workspace: 'payments',
        title: 'Fix the flaky test',
        goal: 'All tests pass',
        state: 'running',
        phase: 'build',
        criteria: [{ id: 'c1', text: 'tests', check: { kind: 'command', command: 'npm test' }, level: 'L2', status: 'pending', evidence: null }],
        limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
        iterations: [],
        guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
        costUsd: 0,
        startedAt: '2026-12-01T00:00:00Z',
        computer: 'studio-pc',
        readOnly: true,
        paneOpen: false,
      },
    ],
  });
  expect(answer.loops).toHaveLength(1);
  expect(answer.loops[0]?.readOnly).toBe(true);
  const shown: LiveProgressSpec[] = [];
  const sync = createLiveProgressSync({ show: async (spec) => void shown.push(spec), cancel: async () => {} });
  await sync.reconcile({
    hosts: [{ id: 'h1', name: 'MacBook Pro' }],
    states: { h1: { protocol: 1, revision: 1, hostName: 'MacBook Pro', workspaces: [], sessions: [] } },
    details: {},
    loopsByHost: { h1: { data: { loops: answer.loops } } },
    viewing: null,
    enabled: true,
    isWorkspaceMuted: () => false,
  });
  // The loop runs on studio-pc: its card names that computer, not this one.
  expect(shown).toHaveLength(1);
  expect(shown[0]?.subText).toContain('studio-pc');
  expect(shown[0]?.subText).not.toContain('MacBook Pro');
});
