import { createElement } from 'react';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import type { MobileClient } from '@/api/client';
import type { MobileLoop, MobileLoops, MobileState } from '@/api/types';
import { resetLanguage } from '@/lib/i18n';

let mockClient: Partial<MobileClient> | undefined;

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));

jest.mock('expo-router', () => ({
  router: { push: jest.fn(), back: jest.fn(), replace: jest.fn() },
}));

jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: () => ['loops'],
}));

jest.mock('@/components/icons', () => ({ Icon: () => null }));

jest.mock('@/store/live', () => {
  const actual = jest.requireActual('@/store/live');
  return {
    ...actual,
    useHostClient: () => mockClient,
  };
});

import { LoopRow, LoopsSummaryBanner } from '@/components/loops';
import { LoopsPoller } from '@/components/loops-poller';
import { useHostsStore, type PairedHost } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { refreshLoops, useLoopsStore } from '@/store/loops';

function makeLoop(overrides: Partial<MobileLoop> = {}): MobileLoop {
  return {
    id: 'loop-1',
    paneId: 'pane-1',
    workspaceId: 'ws-1',
    title: 'Perf test loop',
    goal: 'Avoid duplicate work',
    state: 'passed',
    phase: 'done',
    criteria: [],
    limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [],
    guard: {
      protectedFiles: 1,
      touched: [],
      testsAtStart: 5,
      testsNow: 5,
      skipsAdded: 0,
      flags: [],
    },
    costUsd: 0.1,
    startedAt: '2026-12-01T00:00:00Z',
    finishedAt: '2026-12-01T00:05:00Z',
    activeMinutes: 5,
    activeAt: '2026-12-01T00:05:00Z',
    ...overrides,
  };
}

function makePayload(loops: MobileLoop[]): MobileLoops {
  return { protocol: 1, enabled: true, loops };
}

function makeHostState(revision: number, loopsRevision: number): MobileState {
  return {
    protocol: 1,
    revision,
    loopsRevision,
    hostName: 'Studio',
    workspaces: [],
    sessions: [],
  };
}

const pairedHost: PairedHost = {
  id: 'h-perf',
  name: 'Studio',
  serverId: 'a'.repeat(64),
  relayUrl: 'wss://relay.example.invalid',
  hostPublicKeyB64: 'AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8',
  hostId: 'host-1',
  appVersion: '1.0.0',
  pairedAt: '2026-11-01T00:00:00.000Z',
};

async function flush(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
}

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());

beforeEach(() => {
  mockClient = undefined;
  useLoopsStore.setState({ hosts: {} });
  useLiveStore.setState({
    states: {},
    details: {},
    detailReceivedAt: {},
    capabilities: { 'h-perf': ['loops'] },
    hostIdentity: {},
    commands: {},
  });
  useHostsStore.setState({ hosts: [pairedHost], loaded: true });
});

describe('MC-158 performance: poller request deduplication and idle timer elimination', () => {
  it('deduplicates concurrent GET /m1/loops requests across co-mounted LoopsPoller instances', async () => {
    const loopsFn = jest.fn(async () => makePayload([makeLoop({ id: 'l1', state: 'running' })]));
    mockClient = { loops: loopsFn };
    useLiveStore.getState().applyState('h-perf', makeHostState(3, 3), true);

    let r1: ReactTestRenderer | undefined;
    let r2: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        // Simulate TabsLayout + LoopDetailScreen mounting two pollers for the same host.
        r1 = TestRenderer.create(createElement(LoopsPoller, { hostId: 'h-perf' }));
        r2 = TestRenderer.create(createElement(LoopsPoller, { hostId: 'h-perf' }));
        await flush();
      });
      expect(loopsFn).toHaveBeenCalledTimes(1);

      // Advancing loopsRevision triggers one request across both pollers, not two.
      await act(async () => {
        useLiveStore.getState().applyState('h-perf', makeHostState(4, 4), false);
        await flush();
      });
      expect(loopsFn).toHaveBeenCalledTimes(2);

      // Explicit user refresh still forces a fresh request.
      await act(async () => {
        refreshLoops('h-perf');
        await flush();
      });
      expect(loopsFn).toHaveBeenCalledTimes(3);
    } finally {
      act(() => {
        r1?.unmount();
        r2?.unmount();
      });
    }
  });

  it('starts no setInterval timers for idle Dashboard banner or paused/finished LoopRow items', () => {
    const setIntervalSpy = jest.spyOn(global, 'setInterval');
    let bannerRenderer: ReactTestRenderer | undefined;
    let finishedRowRenderer: ReactTestRenderer | undefined;
    let pausedRowRenderer: ReactTestRenderer | undefined;
    let runningRowRenderer: ReactTestRenderer | undefined;
    try {
      // 1. Dashboard banner with no loops and with only a paused loop starts zero timers.
      act(() => {
        bannerRenderer = TestRenderer.create(createElement(LoopsSummaryBanner));
      });
      expect(setIntervalSpy).toHaveBeenCalledTimes(0);

      act(() => {
        useLoopsStore.getState().apply('h-perf', makePayload([makeLoop({ id: 'p1', state: 'paused' })]), 1);
      });
      expect(setIntervalSpy).toHaveBeenCalledTimes(0);

      // 2. Finished and paused LoopRow items start zero timers.
      act(() => {
        finishedRowRenderer = TestRenderer.create(
          createElement(LoopRow, { hostId: 'h-perf', loop: makeLoop({ state: 'passed' }), first: true, last: false }),
        );
        pausedRowRenderer = TestRenderer.create(
          createElement(LoopRow, { hostId: 'h-perf', loop: makeLoop({ state: 'paused' }), first: false, last: true }),
        );
      });
      expect(setIntervalSpy).toHaveBeenCalledTimes(0);

      // 3. A running LoopRow starts its 15s live timer.
      act(() => {
        runningRowRenderer = TestRenderer.create(
          createElement(LoopRow, { hostId: 'h-perf', loop: makeLoop({ state: 'running' }), first: true, last: true }),
        );
      });
      expect(setIntervalSpy).toHaveBeenCalledTimes(1);
    } finally {
      act(() => {
        bannerRenderer?.unmount();
        finishedRowRenderer?.unmount();
        pausedRowRenderer?.unmount();
        runningRowRenderer?.unmount();
      });
      setIntervalSpy.mockRestore();
    }
  });
});
