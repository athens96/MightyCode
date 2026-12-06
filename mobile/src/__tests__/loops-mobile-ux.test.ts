import React from 'react';
import renderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { KeyboardAvoidingView, ScrollView, Text } from 'react-native';
import type { MobileLoop, MobileLoopDraft, MobileLoopRounds } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';
import { buildMobileLoopReport } from '@/lib/loop-report';
import { spacing } from '@/theme';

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
  return { useBotsStore: store, refreshBots: jest.fn() };
});

jest.mock('@/store/dashboard', () => {
  const { create } = require('zustand');
  const store = create(() => ({ hosts: {}, polls: {} }));
  return { useDashboardStore: store };
});

jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: (hostId?: string) => (hostId ? mockLiveCaps[hostId] : undefined),
  useRunsAntigravity: () => false,
}));

jest.mock('@/store/toast', () => ({
  showToast: jest.fn(),
}));

import { useLoopsStore } from '@/store/loops';
import { LoopAgentNotesCard, LoopOutcomeSummary } from '@/components/loop-report';
import LoopsTab from '../../app/(tabs)/loops';
import LoopCreateScreen from '../../app/host/[hostId]/loop/create';
import LoopDetailScreen from '../../app/host/[hostId]/loop/[loopId]';

const liveStore = (require('@/store/live') as {
  __liveStore: { setState: (next: Record<string, unknown>) => void };
}).__liveStore;

function collectText(tree: ReactTestRenderer): string {
  return tree.root
    .findAllByType(Text)
    .map((node) => {
      const children = node.props.children;
      if (typeof children === 'string' || typeof children === 'number') return String(children);
      if (Array.isArray(children)) {
        return children.filter((c) => typeof c === 'string' || typeof c === 'number').join('');
      }
      return '';
    })
    .join('\n');
}

function makeLoop(over: Partial<MobileLoop> = {}): MobileLoop {
  return {
    id: 'l-ux',
    paneId: 'p-1',
    workspaceId: 'ws-1',
    title: 'Login flow polish',
    goal: 'Polish mobile UX',
    state: 'passed',
    phase: 'done',
    bot: 'uxbot',
    paneOpen: true,
    criteria: [
      {
        id: 'c1',
        text: 'Unit tests pass',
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
        outcome: 'passed',
        failed: [],
        changedFiles: 12,
        added: 60,
        removed: 10,
        costUsd: 0.1,
      },
    ],
    guard: { protectedFiles: 1, touched: [], testsAtStart: 10, testsNow: 12, skipsAdded: 0, flags: [] },
    costUsd: 0.1,
    startedAt: '2026-12-05T10:00:00Z',
    finishedAt: '2026-12-05T10:01:00Z',
    stopReason: 'passed',
    ...over,
  };
}

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());

beforeEach(() => {
  jest.clearAllMocks();
  mockHosts = [{ id: 'h-ux', name: 'Desk' }];
  mockLiveStates = {};
  mockLiveCaps = {};
  mockClient = undefined;
  mockParams = {};
  useLoopsStore.setState({ hosts: {} });
  liveStore.setState({ states: {}, capabilities: {} });
});

describe('mobile loop screen UX ergonomics', () => {
  it('LoopDetailScreen wraps content in KeyboardAvoidingView and handles taps while keyboard is open', async () => {
    const loop = makeLoop({ state: 'running', phase: 'build', finishedAt: null, stopReason: null });
    mockLiveStates['h-ux'] = { hostName: 'Desk', workspaces: [{ id: 'ws-1', name: 'App' }], sessions: [] };
    mockLiveCaps['h-ux'] = ['loops', 'loopControl'];
    mockClient = {
      loopRounds: jest.fn(async () => ({ protocol: 1, rounds: {}, live: null })),
    };
    mockParams = { hostId: 'h-ux', loopId: loop.id };
    useLoopsStore.setState({
      hosts: {
        'h-ux': { data: { protocol: 1, enabled: true, loops: [loop] }, loading: false, unsupported: false },
      },
    });

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(React.createElement(LoopDetailScreen));
      });
      expect(tree!.root.findAllByType(KeyboardAvoidingView).length).toBeGreaterThan(0);
      const outerScroll = tree!.root.findAllByType(ScrollView)[0]!;
      expect(outerScroll.props.keyboardShouldPersistTaps).toBe('handled');
      expect(outerScroll.props.keyboardDismissMode).toBe('on-drag');
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }
  });

  it('LoopsTab search reveals matching loops inside folded groups, supports one-tap clear, and handles keyboard taps', async () => {
    const finishedLoop = makeLoop({ id: 'l-fin', title: 'OAuth login fix', state: 'passed' });
    mockParams = { view: 'loops' };
    useLoopsStore.setState({
      hosts: {
        'h-ux': { data: { protocol: 1, enabled: true, loops: [finishedLoop] }, loading: false, unsupported: false },
      },
    });
    liveStore.setState({
      states: { 'h-ux': { hostName: 'Desk', workspaces: [{ id: 'ws-1', name: 'App' }], sessions: [] } },
      capabilities: { 'h-ux': ['loops', 'loopControl'] },
    });

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(React.createElement(LoopsTab));
      });

      const scroll = tree!.root.findAllByType(ScrollView)[0]!;
      expect(scroll.props.keyboardShouldPersistTaps).toBe('handled');
      expect(scroll.props.keyboardDismissMode).toBe('on-drag');

      // Fold the Finished group so its row is hidden.
      const finishedHeader = tree!.root.findAll(
        (node) =>
          typeof node.props?.onPress === 'function' &&
          node.props?.accessibilityState?.expanded === true,
      )[0];
      expect(finishedHeader).toBeDefined();
      await act(async () => {
        finishedHeader!.props.onPress();
      });
      expect(collectText(tree!)).not.toContain('OAuth login fix');

      // Typing a matching query must immediately reveal the matching loop even though Finished was folded.
      const searchInput = tree!.root.findByProps({ testID: 'loops-search-input' });
      await act(async () => {
        searchInput.props.onChangeText('OAuth');
      });
      expect(collectText(tree!)).toContain('OAuth login fix');

      // Cross-platform clear button resets the query and restores the user's folded state.
      const clearBtn = tree!.root.findByProps({ testID: 'loops-search-clear' });
      await act(async () => {
        clearBtn.props.onPress();
      });
      expect(tree!.root.findByProps({ testID: 'loops-search-input' }).props.value).toBe('');
      expect(collectText(tree!)).not.toContain('OAuth login fix');
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }
  });

  it('AggregatedFilesCard offers a cross-platform clear button when filtering changed files', async () => {
    const loop = makeLoop();
    const files = Array.from({ length: 12 }, (_, idx) => ({
      path: idx === 0 ? 'src/auth/login.ts' : `src/module-${idx}.ts`,
      status: 'M',
      added: 5,
      removed: 1,
    }));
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
          answer: 'Done',
          files,
          more: 0,
          checks: [],
          live: false,
        },
      },
      live: null,
    };
    const report = buildMobileLoopReport(loop, rounds, true);

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(
          React.createElement(LoopOutcomeSummary, {
            loop,
            report,
            onJumpToTurn: () => undefined,
          }),
        );
      });

      expect(tree!.root.findAllByProps({ testID: 'loop-report-files-clear' })).toHaveLength(0);
      const search = tree!.root.findByProps({ testID: 'loop-report-files-search' });
      await act(async () => {
        search.props.onChangeText('login');
      });
      expect(collectText(tree!)).toContain('login.ts');
      expect(collectText(tree!)).not.toContain('module-5.ts');

      const clearBtn = tree!.root.findByProps({ testID: 'loop-report-files-clear' });
      await act(async () => {
        clearBtn.props.onPress();
      });
      expect(tree!.root.findByProps({ testID: 'loop-report-files-search' }).props.value).toBe('');
      expect(collectText(tree!)).toContain('module-5.ts');
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }
  });

  it('LoopCreateScreen provides hitSlop/a11y labels on criteria controls and LoopAgentNotesCard shows multiline input + char counter near cap', async () => {
    mockLiveStates['h-ux'] = {
      hostName: 'Desk',
      workspaces: [{ id: 'ws-1', name: 'App' }],
      sessions: [],
    };
    mockLiveCaps['h-ux'] = ['loops', 'loopControl', 'newPane'];
    const draft: MobileLoopDraft = {
      id: 'd-ux',
      workspaceId: 'ws-1',
      goal: '',
      criteria: [
        {
          id: 'c1',
          text: 'Unit tests pass',
          check: { kind: 'command', name: 'tests', command: 'npm test', cwd: null },
          level: 'L2',
          status: 'pending',
        },
      ],
      limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
    };
    mockClient = { loopDraft: jest.fn(async () => draft), loopStart: jest.fn() };
    mockParams = { hostId: 'h-ux' };

    let createTree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        createTree = renderer.create(React.createElement(LoopCreateScreen));
      });
      const checkbox = createTree!.root.findByProps({ testID: 'loop-create-check-c1' });
      expect(checkbox.props.hitSlop).toBeGreaterThanOrEqual(spacing.md);
      expect(checkbox.props.accessibilityLabel).toBe('Unit tests pass');

      // Add a custom criterion and verify its remove button also has hitSlop.
      await act(async () => {
        createTree!.root.findByProps({ testID: 'loop-create-cmd-input' }).props.onChangeText('npm run lint');
      });
      const addBtn = createTree!.root.findAll(
        (node) => typeof node.props?.onPress === 'function' && node.props?.label === t('loop.ui.create.addCommandButton'),
      )[0];
      await act(async () => {
        addBtn!.props.onPress();
      });
      const removeBtn = createTree!.root.findByProps({ testID: 'loop-create-remove-cmd-2' });
      expect(removeBtn.props.hitSlop).toBeGreaterThanOrEqual(spacing.md);
    } finally {
      if (createTree) await act(async () => createTree!.unmount());
    }

    // LoopAgentNotesCard: multiline input with accessibilityLabel, counter hidden when short and visible >= 400 chars.
    let notesTree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        notesTree = renderer.create(
          React.createElement(LoopAgentNotesCard, {
            loopId: 'l-ux',
            notes: [],
            finished: false,
            canSend: true,
            disabled: false,
            onSendNote: async () => undefined,
          }),
        );
      });
      const input = notesTree!.root.findByProps({ testID: 'loop-note-input' });
      expect(input.props.multiline).toBe(true);
      expect(input.props.accessibilityLabel).toBe(t('loop.ui.notes.placeholder'));
      expect(notesTree!.root.findAllByProps({ testID: 'loop-note-counter' })).toHaveLength(0);

      await act(async () => {
        input.props.onChangeText('a'.repeat(420));
      });
      const counter = notesTree!.root.findByProps({ testID: 'loop-note-counter' });
      expect(counter.props.children.join('')).toBe('420 / 500');
    } finally {
      if (notesTree) await act(async () => notesTree!.unmount());
    }
  });
});
