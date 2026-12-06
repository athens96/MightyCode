import React from 'react';
import renderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { Text } from 'react-native';
import type { MobileLoop, MobileLoopRounds } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';

const mockRouterPush = jest.fn();
const mockRouterReplace = jest.fn();
let mockParams: Record<string, string | undefined> = {};

jest.mock('expo-router', () => ({
  Stack: { Screen: () => null },
  router: {
    push: (...args: unknown[]) => mockRouterPush(...args),
    replace: (...args: unknown[]) => mockRouterReplace(...args),
    back: jest.fn(),
    canGoBack: () => true,
  },
  useLocalSearchParams: () => mockParams,
}));

jest.mock('expo-clipboard', () => ({
  setStringAsync: jest.fn(async () => true),
}));

jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));

jest.mock('@/components/loops-poller', () => ({
  LoopsPoller: () => null,
}));

jest.mock('@/components/sheets', () => ({
  ConfirmDialog: () => null,
}));

jest.mock('@/components/merge-checks-sheet', () => ({
  MergeChecksSheet: () => null,
}));

jest.mock('@/components/assistant-markdown', () => {
  const ReactLib = require('react');
  const { Text: RNText } = require('react-native');
  return {
    AssistantMarkdown: ({ text }: { text: string }) => ReactLib.createElement(RNText, null, text),
  };
});

// Track memoized report subtree render counts through real memo boundaries.
const renderCounts = {
  finalReport: 0,
  outcomeSummary: 0,
  finishBar: 0,
  agentNotes: 0,
};

jest.mock('@/components/loop-report', () => {
  const ReactLib = require('react');
  const actual = jest.requireActual('@/components/loop-report');
  const wrap = <P extends object>(Comp: React.ComponentType<P>, key: keyof typeof renderCounts) =>
    ReactLib.memo(function Tracked(props: P) {
      renderCounts[key] += 1;
      return ReactLib.createElement(Comp, props);
    });
  return {
    ...actual,
    LoopFinalReportSection: wrap(actual.LoopFinalReportSection, 'finalReport'),
    LoopOutcomeSummary: wrap(actual.LoopOutcomeSummary, 'outcomeSummary'),
    LoopFinishBar: wrap(actual.LoopFinishBar, 'finishBar'),
    LoopAgentNotesCard: wrap(actual.LoopAgentNotesCard, 'agentNotes'),
  };
});

let mockHosts: { id: string; name: string }[] = [];
let mockLiveStates: Record<string, unknown> = {};
let mockLiveCaps: Record<string, readonly string[] | undefined> = {};
let mockClient: Record<string, jest.Mock> | undefined;

jest.mock('@/store/hosts', () => ({
  useHostsStore: (sel: (state: { hosts: typeof mockHosts; loaded: boolean }) => unknown) =>
    sel({ hosts: mockHosts, loaded: true }),
  onHostRemoved: () => () => undefined,
}));

jest.mock('@/store/live', () => {
  const { create } = require('zustand');
  const store = create(() => ({
    states: {} as Record<string, unknown>,
    capabilities: {} as Record<string, readonly string[] | undefined>,
    pollErrors: {} as Record<string, string | undefined>,
  }));
  return {
    __liveStore: store,
    useHostState: (hostId?: string) => (hostId ? mockLiveStates[hostId] : undefined),
    useHostClient: () => mockClient,
    useLiveStore: store,
  };
});

jest.mock('@/store/bots', () => {
  const { create } = require('zustand');
  const store = create(() => ({ hosts: {} }));
  return {
    useBotsStore: store,
    refreshBots: jest.fn(),
  };
});

jest.mock('@/store/dashboard', () => {
  const { create } = require('zustand');
  const store = create(() => ({ hosts: {}, polls: {} }));
  return {
    useDashboardStore: store,
  };
});

jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: (hostId?: string) => (hostId ? mockLiveCaps[hostId] : undefined),
  useRunsAntigravity: () => false,
}));

jest.mock('@/store/toast', () => ({
  showToast: jest.fn(),
}));

import { useLoopsStore } from '@/store/loops';
import { PaneLoopBand } from '@/components/loops';
import LoopsTab from '../../app/(tabs)/loops';
import LoopDetailScreen from '../../app/host/[hostId]/loop/[loopId]';

const liveStore = (require('@/store/live') as {
  __liveStore: { setState: (next: Record<string, unknown>) => void };
}).__liveStore;

function makeLoop(over: Partial<MobileLoop> = {}): MobileLoop {
  return {
    id: 'l-perf',
    paneId: 'p-1',
    workspaceId: 'ws-1',
    title: 'Performance test loop',
    goal: 'Avoid redundant re-renders and worktree refreshes',
    state: 'passed',
    phase: 'done',
    bot: 'perfbot',
    paneOpen: true,
    criteria: [
      {
        id: 'c1',
        text: 'Tests pass',
        check: { kind: 'command', name: 'tests', command: 'npm test', cwd: null },
        level: 'L2',
        status: 'passed',
      },
    ],
    limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      {
        n: 1,
        kind: 'build',
        runId: 'r1',
        startedAt: '2026-12-05T10:00:00Z',
        finishedAt: '2026-12-05T10:01:00Z',
        outcome: 'failed',
        failed: ['c1'],
        changedFiles: 1,
        added: 4,
        removed: 1,
        costUsd: 0.05,
      },
      {
        n: 2,
        kind: 'repair',
        runId: 'r2',
        startedAt: '2026-12-05T10:01:00Z',
        finishedAt: '2026-12-05T10:02:00Z',
        outcome: 'passed',
        failed: [],
        changedFiles: 1,
        added: 6,
        removed: 2,
        costUsd: 0.05,
      },
    ],
    guard: { protectedFiles: 1, touched: [], testsAtStart: 10, testsNow: 12, skipsAdded: 0, flags: [] },
    costUsd: 0.1,
    startedAt: '2026-12-05T10:00:00Z',
    finishedAt: '2026-12-05T10:02:00Z',
    stopReason: 'passed',
    ...over,
  };
}

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());

beforeEach(() => {
  jest.clearAllMocks();
  renderCounts.finalReport = 0;
  renderCounts.outcomeSummary = 0;
  renderCounts.finishBar = 0;
  renderCounts.agentNotes = 0;
  mockHosts = [{ id: 'h-perf', name: 'Desk' }];
  mockLiveStates = {};
  mockLiveCaps = {};
  mockClient = undefined;
  mockParams = {};
  useLoopsStore.setState({ hosts: {} });
  liveStore.setState({ states: {}, capabilities: {}, pollErrors: {} });
});

describe('mobile loop screen performance regressions', () => {
  it('LoopDetailScreen refreshes worktree counts at most once and preserves memo boundaries across filter and turn toggles', async () => {
    const loop = makeLoop({ mergedCommit: null });
    const rounds: MobileLoopRounds = {
      protocol: 1,
      rounds: {
        r1: {
          runId: 'r1',
          asked: '',
          plan: [],
          said: [],
          uses: {},
          helpers: [],
          answer: 'Attempt 1',
          files: [],
          more: 0,
          checks: [],
          live: false,
        },
        r2: {
          runId: 'r2',
          asked: '',
          plan: [],
          said: [],
          uses: {},
          helpers: [],
          answer: 'Attempt 2 succeeded',
          files: [{ path: 'src/app.ts', status: 'M', added: 6, removed: 2 }],
          more: 0,
          checks: [],
          live: false,
        },
      },
      live: null,
    };
    mockLiveStates['h-perf'] = {
      hostName: 'Desk',
      workspaces: [{ id: 'ws-1', name: 'App' }],
      sessions: [
        {
          id: 'p-1',
          title: 'Bot',
          status: 'idle',
          // ahead and changed are undefined so the initial worktree refresh effect triggers.
          worktree: { branch: 'mighty/p-1', base: 'main', conflict: false, busy: false },
        },
      ],
    };
    mockLiveCaps['h-perf'] = ['loops', 'loopControl', 'mergeChecks', 'workMap', 'files'];
    const paneWorktreeFn = jest.fn(async () => ({ protocol: 1, done: true }));
    mockClient = {
      loopRounds: jest.fn(async () => rounds),
      paneWorktree: paneWorktreeFn,
    };
    mockParams = { hostId: 'h-perf', loopId: loop.id };
    useLoopsStore.setState({
      hosts: {
        'h-perf': { data: { protocol: 1, enabled: true, loops: [loop] }, loading: false, unsupported: false },
      },
    });

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(React.createElement(LoopDetailScreen));
      });

      // Worktree refresh fired once on open, even after rounds settled and report re-derived.
      expect(paneWorktreeFn).toHaveBeenCalledTimes(1);
      expect(paneWorktreeFn).toHaveBeenCalledWith('p-1', 'refresh', expect.any(Object));

      const beforeCounts = { ...renderCounts };

      // Toggle timeline filter (All -> Issues -> All) and Expand/Collapse All: memoized report subtrees must NOT re-render.
      const issuesTab = tree!.root
        .findAll((node) => typeof node.props?.onPress === 'function')
        .find((node) =>
          node.findAllByType(Text).some((txt) => String(txt.props.children ?? '').includes(t('loop.ui.report.filter.issues'))),
        );
      expect(issuesTab).toBeDefined();
      await act(async () => {
        issuesTab!.props.onPress();
      });

      const allTab = tree!.root
        .findAll((node) => typeof node.props?.onPress === 'function')
        .find((node) =>
          node.findAllByType(Text).some((txt) => String(txt.props.children ?? '') === t('loop.ui.report.filter.all')),
        );
      expect(allTab).toBeDefined();
      await act(async () => {
        allTab!.props.onPress();
      });

      const expandAllBtn = tree!.root
        .findAll((node) => typeof node.props?.onPress === 'function' && node.props.accessibilityRole === 'button')
        .find((node) =>
          node.findAllByType(Text).some((txt) => String(txt.props.children ?? '') === t('loop.ui.report.expandAll')),
        );
      expect(expandAllBtn).toBeDefined();
      await act(async () => {
        expandAllBtn!.props.onPress();
      });

      expect(renderCounts).toEqual(beforeCounts);
      expect(paneWorktreeFn).toHaveBeenCalledTimes(1);
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }
  });

  it('PaneLoopBand does not re-render for a non-loop session when unrelated loops on the same host update', async () => {
    const otherLoop = makeLoop({ id: 'l-other', paneId: 'p-other', state: 'running', costUsd: 0.1 });
    useLoopsStore.setState({
      hosts: {
        'h-perf': { data: { protocol: 1, enabled: true, loops: [otherLoop] }, loading: false, unsupported: false },
      },
    });

    let renders = 0;
    const onRender = () => {
      renders += 1;
    };

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(
          React.createElement(
            React.Profiler,
            { id: 'pane-loop-band', onRender },
            React.createElement(PaneLoopBand, { hostId: 'h-perf', sessionId: 'p-chat-unrelated' }),
          ),
        );
      });
      expect(renders).toBe(1);

      // Push 5 updates for an unrelated running loop on the same host.
      for (let i = 1; i <= 5; i += 1) {
        await act(async () => {
          useLoopsStore.getState().applyRecord('h-perf', { ...otherLoop, costUsd: 0.1 + i * 0.05 });
        });
      }
      expect(renders).toBe(1);
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }
  });

  it('HostLoopsSection selector stays stable under Zustand live updates when host state is unloaded', async () => {
    mockParams = { view: 'loops' };
    useLoopsStore.setState({
      hosts: {
        'h-perf': { data: { protocol: 1, enabled: true, loops: [] }, loading: false, unsupported: false },
      },
    });
    liveStore.setState({
      states: {},
      capabilities: { 'h-perf': ['loops', 'loopControl'] },
      pollErrors: {},
    });

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(React.createElement(LoopsTab));
      });
      // Previously `states[host.id]?.workspaces ?? []` threw React's "getSnapshot should be cached" / infinite re-render under Zustand.
      for (let i = 0; i < 3; i += 1) {
        await act(async () => {
          liveStore.setState({
            states: { 'other-host': { hostName: `Other ${i}`, workspaces: [], sessions: [] } },
          });
        });
      }
      expect(tree!.root.findAllByType(Text).length).toBeGreaterThan(0);
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }
  });
});
