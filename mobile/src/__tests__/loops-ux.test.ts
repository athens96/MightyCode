import { createElement } from 'react';
import { RefreshControl } from 'react-native';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import type { MobileClient } from '@/api/client';
import type { MobileLoop, MobileLoopRounds, MobileLoops, MobileState } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';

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

jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));

jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: () => ['loops'],
}));

jest.mock('@/hooks/use-now', () => ({
  useNow: () => Date.parse('2026-12-01T00:20:00Z'),
}));

jest.mock('@/hooks/use-long-poll', () => ({
  useLongPoll: () => ({ loading: false, error: undefined, needsRepair: false, refresh: jest.fn() }),
}));

jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/components/sheets', () => ({ ConfirmDialog: () => null }));
jest.mock('@/components/host-workspaces', () => ({ HostWorkspaces: () => null }));
jest.mock('@/components/screen-share-entry', () => ({ ScreenShareEntry: () => null }));
jest.mock('@/components/app-update-banner', () => ({ AppUpdateBanner: () => null }));

jest.mock('@/store/live', () => {
  const actual = jest.requireActual('@/store/live');
  return {
    ...actual,
    useHostClient: () => mockClient,
  };
});

import { useHostsStore, type PairedHost } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useLoopsStore } from '@/store/loops';
import HostScreen from '../../app/host/[hostId]/index';
import LoopDetailScreen from '../../app/host/[hostId]/loop/[loopId]';

function makeLoop(overrides: Partial<MobileLoop> = {}): MobileLoop {
  return {
    id: 'loop-ux-1',
    paneId: 'pane-1',
    workspaceId: 'ws-1',
    title: 'UX test loop',
    goal: 'Smooth mobile experience',
    state: 'running',
    phase: 'verify',
    criteria: [
      {
        id: 'c1',
        text: 'Unit tests',
        check: { kind: 'command', command: 'npm test', cwd: null },
        level: 'L2',
        status: 'passed',
        evidence: null,
      },
    ],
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
  id: 'h-ux',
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
    capabilities: { 'h-ux': ['loops'] },
    hostIdentity: {},
    commands: {},
  });
  useHostsStore.setState({ hosts: [pairedHost], loaded: true });
});

describe('MC-158 UX: pull-to-refresh stability, touch guidance, and host active loop count', () => {
  it('does not bounce RefreshControl during background polling, only on explicit user pull-to-refresh', async () => {
    const loop = makeLoop({ id: 'l-pull', requireNewTest: true });
    let resolvePullLoops!: (v: MobileLoops) => void;
    let resolvePullRounds!: (v: MobileLoopRounds) => void;
    let calls = 0;
    mockClient = {
      loops: jest.fn(() => {
        calls += 1;
        if (calls <= 1) return Promise.resolve(makePayload([loop]));
        return new Promise<MobileLoops>((resolve) => {
          resolvePullLoops = resolve;
        });
      }),
      loopRounds: jest.fn(() => {
        if (calls <= 1) return Promise.resolve({ protocol: 1, rounds: {}, live: null });
        return new Promise<MobileLoopRounds>((resolve) => {
          resolvePullRounds = resolve;
        });
      }),
    };
    useLoopsStore.getState().apply('h-ux', makePayload([loop]), 1);
    useLiveStore.getState().applyState('h-ux', makeHostState(1, 1), true);
    mockParams = { hostId: 'h-ux', loopId: 'l-pull' };

    let renderer: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        renderer = TestRenderer.create(createElement(LoopDetailScreen));
        await flush();
      });

      // Background poll marking `loading: true` must NOT pop open RefreshControl.
      await act(async () => {
        useLoopsStore.getState().mark('h-ux', { loading: true });
      });
      const rcBeforePull = renderer!.root.findByType(RefreshControl);
      expect(rcBeforePull.props.refreshing).toBe(false);

      // Clear background loading, then trigger an explicit user pull-to-refresh.
      await act(async () => {
        useLoopsStore.getState().mark('h-ux', { loading: false });
      });
      await act(async () => {
        renderer!.root.findByType(RefreshControl).props.onRefresh();
      });
      expect(renderer!.root.findByType(RefreshControl).props.refreshing).toBe(true);

      // Once both loops and rounds finish, RefreshControl stops spinning.
      await act(async () => {
        resolvePullLoops(makePayload([loop]));
        resolvePullRounds({ protocol: 1, rounds: {}, live: null });
        await flush();
      });
      expect(renderer!.root.findByType(RefreshControl).props.refreshing).toBe(false);

      // Also verifies touch-friendly explanation is visible under `requireNewTest`.
      expect(collectText(renderer!)).toContain(t('loop.ui.criteria.needsNewTestHelp'));
    } finally {
      act(() => {
        renderer?.unmount();
      });
    }
  });

  it('shows active loop count on the Host screen button when loops are active on that host', async () => {
    const loops = [
      makeLoop({ id: 'l1', state: 'running' }),
      makeLoop({ id: 'l2', state: 'paused' }),
      makeLoop({ id: 'l3', state: 'passed' }),
    ];
    mockClient = {
      loops: jest.fn(async () => makePayload(loops)),
    };
    useLoopsStore.getState().apply('h-ux', makePayload(loops), 1);
    useLiveStore.getState().applyState('h-ux', makeHostState(1, 1), true);
    mockParams = { hostId: 'h-ux' };

    let renderer: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        renderer = TestRenderer.create(createElement(HostScreen));
        await flush();
      });
      expect(collectText(renderer!)).toContain(t('phone.loops.view.loopsCount', { count: 2 }));

      // Once all loops finish, the button reverts to the plain tab label.
      await act(async () => {
        useLoopsStore.getState().apply('h-ux', makePayload([makeLoop({ id: 'l3', state: 'passed' })]), 2);
      });
      const textAfter = collectText(renderer!);
      expect(textAfter).toContain(t('loop.ui.tab'));
      expect(textAfter).not.toContain(t('phone.loops.view.loopsCount', { count: 2 }));
    } finally {
      act(() => {
        renderer?.unmount();
      });
    }
  });
});
