import React from 'react';
import renderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { ScrollView, Text, TextInput } from 'react-native';
import { ApiError } from '@/api/client';
import type { MobileLoop, MobileLoopDraft, MobileLoopRounds } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';
import {
  buildMobileLoopStartPayload,
  formFromDraft,
  parseLoopDraft,
} from '@/lib/loops';
import { spacing } from '@/theme';

const mockRouterPush = jest.fn();
const mockRouterReplace = jest.fn();
const mockRouterBack = jest.fn();
const mockShowToast = jest.fn();
let mockParams: Record<string, string | undefined> = {};

jest.mock('expo-router', () => ({
  Stack: { Screen: () => null },
  router: {
    push: (...args: unknown[]) => mockRouterPush(...args),
    replace: (...args: unknown[]) => mockRouterReplace(...args),
    back: () => mockRouterBack(),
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
  useHostsStore: (sel: (state: { hosts: typeof mockHosts }) => unknown) => sel({ hosts: mockHosts }),
  onHostRemoved: () => () => undefined,
}));

jest.mock('@/store/live', () => ({
  useHostState: (hostId?: string) => (hostId ? mockLiveStates[hostId] : undefined),
  useHostClient: () => mockClient,
  useLiveStore: (
    sel: (state: {
      states: typeof mockLiveStates;
      capabilities: typeof mockLiveCaps;
    }) => unknown,
  ) => sel({ states: mockLiveStates, capabilities: mockLiveCaps }),
}));

jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: (hostId?: string) => (hostId ? mockLiveCaps[hostId] : undefined),
  useRunsAntigravity: () => false,
}));

jest.mock('@/store/toast', () => ({
  showToast: (...args: unknown[]) => mockShowToast(...args),
}));

import { applyLoopRecord, useLoopsStore, type LoopsByHost } from '@/store/loops';
import { LoopAgentNotesCard } from '@/components/loop-report';
import LoopCreateScreen from '../../app/host/[hostId]/loop/create';
import LoopDetailScreen from '../../app/host/[hostId]/loop/[loopId]';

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
    id: 'l-corr',
    paneId: 'p-1',
    workspaceId: 'ws-1',
    title: 'Correctness test loop',
    goal: 'Verify edge cases and error handling',
    state: 'passed',
    phase: 'done',
    bot: 'loopbot',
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

function makeDraft(workspaceId: string, cmd: string): MobileLoopDraft {
  return {
    id: `draft-${workspaceId}`,
    workspaceId,
    goal: '',
    criteria: [
      {
        id: `c-${workspaceId}`,
        text: `Check ${workspaceId}`,
        check: { kind: 'command', name: workspaceId, command: cmd, cwd: null },
        level: 'L2',
        status: 'pending',
      },
    ],
    limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
  };
}

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());

beforeEach(() => {
  jest.clearAllMocks();
  mockHosts = [{ id: 'h-corr', name: 'Desk' }];
  mockLiveStates = {};
  mockLiveCaps = {};
  mockClient = undefined;
  mockParams = {};
  useLoopsStore.setState({ hosts: {} });
});

describe('mobile loop screen correctness and error handling', () => {
  it('parseLoopDraft falls back from zero limits and applyLoopRecord seeds unloaded host store', () => {
    const draft = parseLoopDraft({
      id: 'd1',
      workspaceId: 'ws-1',
      criteria: [
        { id: 'c1', text: 'Tests', check: { kind: 'command', command: 'npm test' }, level: 'L2', status: 'pending' },
      ],
      limits: { maxIterations: 0, maxMinutes: 0, maxCostUsd: 0 },
    });
    expect(draft.limits.maxIterations).toBeGreaterThanOrEqual(1);
    expect(draft.limits.maxMinutes).toBeGreaterThanOrEqual(1);
    expect(draft.limits.maxCostUsd).toBeGreaterThanOrEqual(0.1);

    const built = buildMobileLoopStartPayload(
      { workspaceId: 'ws-1', agent: 'claude' },
      formFromDraft(draft, 'Goal'),
    );
    expect(built.ok).toBe(true);

    const started = makeLoop({ id: 'l-brand-new', state: 'running' });
    const next: LoopsByHost = applyLoopRecord({}, 'h-corr', started);
    expect(next['h-corr']?.data?.loops).toEqual([started]);
    expect(next['h-corr']?.data?.enabled).toBe(true);
  });

  it('LoopCreateScreen recovers from draft errors via Retry and blocks stale cross-workspace submission', async () => {
    mockLiveStates['h-corr'] = {
      hostName: 'Desk',
      workspaces: [
        { id: 'ws-a', name: 'Alpha' },
        { id: 'ws-b', name: 'Beta' },
      ],
      sessions: [],
    };
    mockLiveCaps['h-corr'] = ['loops', 'loopControl', 'newPane'];

    let resolveWsB: ((value: MobileLoopDraft) => void) | null = null;
    let wsAAttempts = 0;
    const draftFn = jest.fn((wsId: string) => {
      if (wsId === 'ws-a') {
        wsAAttempts += 1;
        if (wsAAttempts === 1) return Promise.reject(new Error('Temporary draft failure'));
        return Promise.resolve(makeDraft('ws-a', 'npm test -- alpha'));
      }
      return new Promise<MobileLoopDraft>((resolve) => {
        resolveWsB = resolve;
      });
    });
    const startFn = jest.fn(async () => makeLoop({ id: 'l-created', workspaceId: 'ws-b', state: 'running' }));
    mockClient = { loopDraft: draftFn, loopStart: startFn };
    mockParams = { hostId: 'h-corr' };

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(React.createElement(LoopCreateScreen));
      });
      // Initial draft error offers a Retry button instead of dead-ending.
      expect(collectText(tree!)).toContain('Temporary draft failure');
      const retryBtn = tree!.root.findAll(
        (node) => typeof node.props?.onPress === 'function' && node.props?.label === t('phone.files.retry'),
      )[0];
      expect(retryBtn).toBeDefined();

      await act(async () => {
        retryBtn!.props.onPress();
      });
      expect(collectText(tree!)).toContain('npm test -- alpha');

      // Switch to workspace Beta while its draft is still pending: Alpha's criteria must be hidden and Start disabled.
      const betaChip = tree!.root.findAll(
        (node) => typeof node.props?.onPress === 'function' && node.props?.label === 'Beta',
      )[0];
      expect(betaChip).toBeDefined();
      await act(async () => {
        betaChip!.props.onPress();
      });
      expect(collectText(tree!)).not.toContain('npm test -- alpha');
      expect(startFn).not.toHaveBeenCalled();

      // Once Beta's draft resolves, Beta's criteria appear and Start submits Beta's criteria.
      await act(async () => {
        resolveWsB?.(makeDraft('ws-b', 'cargo test -- beta'));
      });
      expect(collectText(tree!)).toContain('cargo test -- beta');
      const goalInput = tree!.root.findByProps({ testID: 'loop-create-goal' });
      await act(async () => {
        goalInput.props.onChangeText('Run Beta loop');
      });
      const startBtn = tree!.root.findAll(
        (node) => typeof node.props?.onPress === 'function' && node.props?.label === t('loop.ui.create.start'),
      )[0];
      await act(async () => {
        startBtn!.props.onPress();
      });
      expect(startFn).toHaveBeenCalledWith(
        expect.objectContaining({
          workspaceId: 'ws-b',
          criteria: [expect.objectContaining({ check: expect.objectContaining({ command: 'cargo test -- beta' }) })],
        }),
      );
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }
  });

  it('LoopDetailScreen scrolls with turnListY offset, jumps to filtered-out turns, and surfaces silent merge failures', async () => {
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
          answer: 'Iteration 1 failed',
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
          answer: 'Iteration 2 fixed everything',
          files: [],
          more: 0,
          checks: [],
          live: false,
        },
      },
      live: null,
    };
    mockLiveStates['h-corr'] = {
      hostName: 'Desk',
      workspaces: [{ id: 'ws-1', name: 'App' }],
      sessions: [
        {
          id: 'p-1',
          title: 'Bot',
          status: 'idle',
          worktree: { branch: 'mighty/p-1', base: 'main', ahead: 1, changed: 0, conflict: false, busy: false },
        },
      ],
    };
    mockLiveCaps['h-corr'] = ['loops', 'loopControl', 'mergeChecks'];
    const paneWorktreeFn = jest.fn(async () => ({ protocol: 1, done: false }));
    mockClient = {
      loopRounds: jest.fn(async () => rounds),
      paneWorktree: paneWorktreeFn,
    };
    mockParams = { hostId: 'h-corr', loopId: loop.id };
    useLoopsStore.setState({
      hosts: {
        'h-corr': { data: { protocol: 1, enabled: true, loops: [loop] }, loading: false, unsupported: false },
      },
    });

    const scrollToSpy = jest.spyOn(ScrollView.prototype, 'scrollTo').mockImplementation(() => undefined);
    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(React.createElement(LoopDetailScreen));
      });

      // Measure timelineSection (y=400) and inner turn list (y=120), plus i2 turn item (y=50).
      const timelineSection = tree!.root.findAll(
        (node) => typeof node.props?.onLayout === 'function' && node.props?.testID === undefined,
      );
      const turnList = tree!.root.findByProps({ testID: 'loop-turn-list' });
      const timelineParent = timelineSection.find((node) => node.findAllByProps({ testID: 'loop-turn-list' }).length > 0);
      expect(timelineParent).toBeDefined();
      await act(async () => {
        timelineParent!.props.onLayout({ nativeEvent: { layout: { y: 400 } } });
        turnList.props.onLayout({ nativeEvent: { layout: { y: 120 } } });
      });

      // Filter down to Issues only (hides passed turn i2).
      const issuesTab = tree!.root.findAll(
        (node) => typeof node.props?.onPress === 'function',
      ).find((node) =>
        node.findAllByType(Text).some((txt) => String(txt.props.children ?? '').includes(t('loop.ui.report.filter.issues'))),
      );
      expect(issuesTab).toBeDefined();
      await act(async () => {
        issuesTab!.props.onPress();
      });
      expect(tree!.root.findAllByProps({ testID: 'loop-turn-item-i2' })).toHaveLength(0);

      // Tap turn i2 in the horizontal turn strip: must clear the filter and scroll once i2 lays out.
      const strip = tree!.root.findByProps({ testID: 'loop-turn-strip' });
      const i2StripBtn = strip
        .findAll((node) => typeof node.props?.onPress === 'function' && node.props.accessibilityRole === 'button')
        .find((node) =>
          node.findAllByType(Text).some((txt) => String(txt.props.children ?? '') === t('loop.ui.iterationNumber', { n: 2 })),
        );
      expect(i2StripBtn).toBeDefined();
      await act(async () => {
        i2StripBtn!.props.onPress();
      });
      const i2Item = tree!.root.findByProps({ testID: 'loop-turn-item-i2' });
      await act(async () => {
        i2Item.props.onLayout({ nativeEvent: { layout: { y: 50 } } });
      });
      expect(scrollToSpy).toHaveBeenCalledWith({
        y: 400 + 120 + 50 - spacing.lg,
        animated: true,
      });

      // Merge reply `{ done: false }` without a message must still show fallback error feedback.
      const mergeBtn = tree!.root.findAll(
        (node) => typeof node.props?.onPress === 'function' && node.props?.label === t('loop.ui.detail.merge'),
      )[0];
      expect(mergeBtn).toBeDefined();
      await act(async () => {
        mergeBtn!.props.onPress();
      });
      expect(paneWorktreeFn).toHaveBeenCalledWith('p-1', 'merge', undefined, false);
      expect(mockShowToast).toHaveBeenCalledWith(t('phone.error.unknown'), 'error');
      expect(collectText(tree!)).toContain(t('phone.error.unknown'));
    } finally {
      scrollToSpy.mockRestore();
      if (tree) await act(async () => tree!.unmount());
    }
  });

  it('LoopAgentNotesCard uses describeError for ApiError(401) and keeps the draft on send failure', async () => {
    const onSendNote = jest.fn(async () => {
      throw new ApiError(401, 'raw-unauth');
    });

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(
          React.createElement(LoopAgentNotesCard, {
            loopId: 'l-note',
            notes: [],
            finished: false,
            canSend: true,
            disabled: false,
            onSendNote,
          }),
        );
      });

      const input = tree!.root.findByProps({ testID: 'loop-note-input' });
      await act(async () => {
        input.props.onChangeText('Do not lose this message');
      });
      const sendBtn = tree!.root.findAll(
        (node) => typeof node.props?.onPress === 'function' && node.props?.label === t('loop.ui.notes.send'),
      )[0];
      await act(async () => {
        await sendBtn!.props.onPress();
      });

      expect(collectText(tree!)).toContain(t('phone.hosts.reachability.unauthorized'));
      expect(tree!.root.findByProps({ testID: 'loop-note-input' }).props.value).toBe('Do not lose this message');
      expect(tree!.root.findAllByType(TextInput)[0]?.props.value).toBe('Do not lose this message');
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }
  });
});
