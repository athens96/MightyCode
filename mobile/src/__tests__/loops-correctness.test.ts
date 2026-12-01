import { createElement } from 'react';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import type { MobileClient } from '@/api/client';
import type { MobileLoop, MobileLoops, MobileState } from '@/api/types';
import { resetLanguage } from '@/lib/i18n';

let mockParams: Record<string, string> = {};
let mockClient: Partial<MobileClient> | undefined;

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));

jest.mock('expo-router', () => ({
  Stack: Object.assign(() => null, { Screen: () => null }),
  router: { push: jest.fn(), back: jest.fn(), replace: jest.fn() },
  useLocalSearchParams: () => mockParams,
}));

jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: () => ['loops'],
}));

jest.mock('@/hooks/use-now', () => ({
  useNow: () => Date.parse('2026-12-01T00:20:00Z'),
}));

jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/components/sheets', () => ({ ConfirmDialog: () => null }));

jest.mock('@/store/live', () => {
  const actual = jest.requireActual('@/store/live');
  return {
    ...actual,
    useHostClient: () => mockClient,
  };
});

import { LoopsPoller } from '@/components/loops-poller';
import { useHostsStore, type PairedHost } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { applyLoops, markLoops, useLoopsStore, type LoopsByHost } from '@/store/loops';
import LoopDetailScreen from '../../app/host/[hostId]/loop/[loopId]';

function makeLoop(overrides: Partial<MobileLoop> = {}): MobileLoop {
  return {
    id: 'loop-1',
    paneId: 'pane-1',
    workspaceId: 'ws-1',
    title: 'Fix tests',
    goal: 'Make all tests pass',
    state: 'running',
    phase: 'build',
    criteria: [
      {
        id: 'c1',
        text: 'Unit tests',
        check: { kind: 'command', command: 'npm test', cwd: null },
        level: 'L2',
        status: 'pending',
        evidence: null,
      },
    ],
    limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      {
        n: 1,
        kind: 'build',
        runId: 'run-1',
        startedAt: '2026-12-01T00:00:00Z',
        finishedAt: '2026-12-01T00:05:00Z',
        outcome: 'failed',
        failed: ['c1'],
        changedFiles: 1,
        added: 2,
        removed: 1,
        costUsd: 0.1,
      },
    ],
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
  id: 'h1',
  name: 'Studio',
  serverId: 'a'.repeat(64),
  relayUrl: 'wss://relay.example.invalid',
  hostPublicKeyB64: 'AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8',
  hostId: 'host-1',
  appVersion: '1.0.0',
  pairedAt: '2026-11-01T00:00:00.000Z',
};

function collectText(renderer: ReactTestRenderer): string {
  const out: string[] = [];
  const walk = (node: unknown) => {
    if (typeof node === 'string' || typeof node === 'number') {
      out.push(String(node));
      return;
    }
    if (Array.isArray(node)) {
      node.forEach(walk);
      return;
    }
    if (node && typeof node === 'object' && 'children' in node) {
      walk((node as { children?: unknown }).children);
    }
  };
  walk(renderer.toJSON());
  return out.join(' ');
}

async function flush(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
}

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());

beforeEach(() => {
  mockParams = {};
  mockClient = undefined;
  useLoopsStore.setState({ hosts: {} });
  useLiveStore.setState({
    states: {},
    details: {},
    detailReceivedAt: {},
    capabilities: { h1: ['loops'] },
    hostIdentity: {},
    commands: {},
  });
  useHostsStore.setState({ hosts: [pairedHost], loaded: true });
});

describe('MC-158 correctness: host restart revision reset, loading recovery, route param safety, and rounds error surfacing', () => {
  it('clears stuck loading when dropping a genuinely stale revision in applyLoops', () => {
    let state: LoopsByHost = {};
    state = applyLoops(state, 'h1', makePayload([makeLoop({ title: 'Newer' })]), 5);
    expect(applyLoops(state, 'h1', makePayload([makeLoop({ title: 'Older' })]), 2)).toBe(state);

    state = markLoops(state, 'h1', { loading: true });
    const afterStale = applyLoops(state, 'h1', makePayload([makeLoop({ title: 'Older' })]), 2);
    expect(afterStale.h1?.loading).toBe(false);
    expect(afterStale.h1?.revision).toBe(5);
    expect(afterStale.h1?.data?.loops[0]?.title).toBe('Newer');
  });

  it('accepts fresh loops after a host restart resets loopsRevision from 12 down to 1', async () => {
    const responses: MobileLoops[] = [
      makePayload([makeLoop({ id: 'l-before', title: 'Before restart' })]),
      makePayload([makeLoop({ id: 'l-after', title: 'After restart' })]),
    ];
    mockClient = {
      loops: jest.fn(async () => responses.shift() ?? makePayload([])),
    };
    useLiveStore.getState().applyState('h1', makeHostState(12, 12), true);

    let renderer: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        renderer = TestRenderer.create(createElement(LoopsPoller, { hostId: 'h1' }));
        await flush();
      });
      expect(useLoopsStore.getState().hosts.h1?.revision).toBe(12);
      expect(useLoopsStore.getState().hosts.h1?.data?.loops[0]?.title).toBe('Before restart');

      // Desktop restarts: fresh `/m1/state` resets `loopsRevision` back to 1.
      await act(async () => {
        useLiveStore.getState().applyState('h1', makeHostState(1, 1), true);
        await flush();
      });
      expect(useLoopsStore.getState().hosts.h1?.loading).toBe(false);
      expect(useLoopsStore.getState().hosts.h1?.revision).toBe(1);
      expect(useLoopsStore.getState().hosts.h1?.data?.loops[0]?.title).toBe('After restart');

      // Without a restart, an out-of-order slower response for revision 1 must not overwrite revision 2.
      let resolveSlow!: (value: MobileLoops) => void;
      const slowClient = {
        loops: jest.fn(
          () =>
            new Promise<MobileLoops>((resolve) => {
              resolveSlow = resolve;
            }),
        ),
      };
      mockClient = slowClient;
      await act(async () => {
        renderer!.update(createElement(LoopsPoller, { hostId: 'h1', everyMs: 60_000 }));
      });
      // Before the slow rev-1 request resolves, a concurrent read advances live & store state to rev 2.
      await act(async () => {
        useLiveStore.getState().applyState('h1', makeHostState(2, 2), false);
        useLoopsStore.getState().apply('h1', makePayload([makeLoop({ id: 'l-v2', title: 'Rev 2' })]), 2);
        resolveSlow(makePayload([makeLoop({ id: 'l-v1', title: 'Stale Rev 1' })]));
        await flush();
      });
      expect(useLoopsStore.getState().hosts.h1?.revision).toBe(2);
      expect(useLoopsStore.getState().hosts.h1?.data?.loops[0]?.title).toBe('Rev 2');
    } finally {
      act(() => {
        renderer?.unmount();
      });
    }
  });

  it('handles percent signs in loopId without throwing URIError and surfaces loopRounds fetch errors', async () => {
    const loopWithPercent = makeLoop({ id: 'loop%100', title: 'Fix 100% failure' });
    useLoopsStore.getState().apply('h1', makePayload([loopWithPercent]), 1);
    useLiveStore.getState().applyState('h1', makeHostState(1, 1), true);
    mockParams = { hostId: 'h1', loopId: 'loop%100' };
    mockClient = {
      loops: jest.fn(async () => makePayload([loopWithPercent])),
      loopRounds: jest.fn(async () => {
        throw new Error('rounds offline');
      }),
    };

    let renderer: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        renderer = TestRenderer.create(createElement(LoopDetailScreen));
        await flush();
      });
      const rendered = collectText(renderer!);
      expect(rendered).toContain('Fix 100% failure');
      expect(rendered).toContain('rounds offline');
      expect(mockClient.loopRounds).toHaveBeenCalledWith('loop%100', expect.any(Object));
    } finally {
      act(() => {
        renderer?.unmount();
      });
    }
  });
});
