import React from 'react';
import renderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { Text } from 'react-native';
import type { MobileLoop, MobileLoopRounds } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';
import {
  criterionTitle,
  failedCriterionLabel,
  normalizeCheckFolder,
} from '@/lib/loops';
import { buildMobileLoopReport } from '@/lib/loop-report';

const mockRouterPush = jest.fn();
const mockRouterReplace = jest.fn();
const mockRouterBack = jest.fn();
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
  showToast: jest.fn(),
}));

import { useLoopsStore } from '@/store/loops';
import { LoopRoundCard, PaneLoopBand } from '@/components/loops';
import { LoopAgentNotesCard, LoopOutcomeSummary } from '@/components/loop-report';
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
    id: 'l-sec',
    paneId: 'p-1',
    workspaceId: 'ws-1',
    title: 'Security test loop',
    goal: 'Verify sanitization and route encoding',
    state: 'passed',
    phase: 'done',
    bot: 'secbot',
    paneOpen: true,
    criteria: [
      {
        id: 'c1',
        text: 'Unit\u202Etests\u0007pass',
        check: { kind: 'command', name: 'unit\u2066', command: 'npm test', cwd: null },
        level: 'L2',
        status: 'failed',
        evidence: { level: 'L2', summary: 'failed', at: '2026-12-05T10:01:00Z', durationMs: 250 },
      },
    ],
    limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      {
        n: 1,
        kind: 'build',
        runId: 'r1',
        startedAt: '2026-12-05T10:00:00Z',
        finishedAt: '2026-12-05T10:02:00Z',
        outcome: 'passed',
        failed: ['c1'],
        changedFiles: 1,
        added: 5,
        removed: 1,
        costUsd: 0.1,
      },
    ],
    judgements: [
      {
        at: 'malformed\u202Etimestamp\u0007',
        agent: 'claude\u202E',
        model: 'sonnet\u2066evil\u0008',
        verdict: 'met',
        reason: 'looks\u202Egood',
        costUsd: 0.02,
      },
    ],
    agentNotes: [
      {
        id: 'n1',
        at: 'bad\u202Eclock\u0007',
        from: 'user\u202E',
        text: 'note\u2066text',
        delivered: false,
      },
    ],
    guard: { protectedFiles: 1, touched: [], testsAtStart: 10, testsNow: 11, skipsAdded: 0, flags: [] },
    costUsd: 0.1,
    startedAt: '2026-12-05T10:00:00Z',
    finishedAt: '2026-12-05T10:02:00Z',
    stopReason: 'passed',
    mergedCommit: '12345678abcdef',
    ...over,
  };
}

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());

beforeEach(() => {
  jest.clearAllMocks();
  mockHosts = [{ id: 'h-sec', name: 'Desk' }];
  mockLiveStates = {};
  mockLiveCaps = {};
  mockClient = undefined;
  mockParams = {};
  useLoopsStore.setState({ hosts: {} });
});

describe('mobile loop screen security hardening', () => {
  it('rejects NUL and control characters in custom check folders', () => {
    expect(normalizeCheckFolder('packages/mobile')).toBe('packages/mobile');
    expect(normalizeCheckFolder('packages\u0000/mobile')).toBeNull();
    expect(normalizeCheckFolder('packages\n../etc')).toBeNull();
    expect(normalizeCheckFolder('sub\u001B[31mdir')).toBeNull();
    expect(normalizeCheckFolder('sub\u007Fdir')).toBeNull();
  });

  it('strips Unicode Bidi overrides and C0/C1 control characters from criteria, round cards, judge metadata, and fallback clocks', async () => {
    const loop = makeLoop();
    expect(criterionTitle(loop.criteria[0]!)).toBe('Unittestspass');
    expect(failedCriterionLabel('c1', loop.criteria)).toBe('Unittestspass');

    const rounds: MobileLoopRounds = {
      protocol: 1,
      rounds: {
        r1: {
          runId: 'r1',
          asked: 'Prompt\u202Eoverride\u0007body',
          plan: [{ text: 'Step\u2066hidden\u0008plan', status: 'completed', files: 0 }],
          said: [{ at: '2026-12-05T10:01:00Z', text: 'Agent\u202Espoof\u0007line' }],
          uses: {},
          helpers: [],
          answer: 'Done\u202Esafely',
          files: [],
          more: 0,
          checks: [],
          live: false,
        },
      },
      live: null,
    };
    const report = buildMobileLoopReport(loop, rounds, true);
    const turn = report.turns[0]!;

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(
          React.createElement(
            React.Fragment,
            null,
            React.createElement(LoopRoundCard, {
              loop,
              turn,
              why: 'Why\u202Espoof\u0007text',
              round: rounds.rounds.r1 ?? null,
              open: true,
              now: 0,
              onToggle: () => undefined,
            }),
            React.createElement(LoopOutcomeSummary, {
              loop,
              report,
              onJumpToTurn: () => undefined,
            }),
            React.createElement(LoopAgentNotesCard, {
              loopId: loop.id,
              notes: loop.agentNotes ?? [],
              finished: true,
              canSend: false,
              disabled: false,
              onSendNote: async () => undefined,
            }),
          ),
        );
      });

      // Reveal the hidden "asked" box as well so round.asked is asserted.
      const showAskedBtn = tree!.root.findAll(
        (node) => typeof node.props?.onPress === 'function' && node.props.accessibilityRole === 'button',
      ).find((node) => {
        const texts = node.findAllByType(Text).map((n) => String(n.props.children ?? ''));
        return texts.some((txt) => txt.includes(t('loop.ui.round.showAsked')));
      });
      expect(showAskedBtn).toBeDefined();
      await act(async () => {
        showAskedBtn!.props.onPress();
      });

      const rendered = collectText(tree!);
      expect(rendered).toContain('Promptoverridebody');
      expect(rendered).toContain('Stephiddenplan');
      expect(rendered).toContain('Agentspoofline');
      expect(rendered).toContain('Whyspooftext');
      expect(rendered).toContain('sonnetevil');
      expect(rendered).toContain('malformedtimestamp');
      expect(rendered).toContain('badclock');
      expect(rendered).not.toMatch(/[\u202A-\u202E\u2066-\u2069\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F]/);
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }
  });

  it('percent-encodes host-supplied paneId, workspaceId, and loopId in router navigation to block in-app path traversal', async () => {
    const traversalLoop = makeLoop({
      id: 'loop/../evil?x=1',
      paneId: '../loop/create?workspaceId=stolen',
      workspaceId: '../../host/other/session/s1',
      mergedCommit: '12345678',
      paneOpen: true,
    });
    mockLiveStates['h-sec'] = {
      hostName: 'Desk',
      workspaces: [{ id: traversalLoop.workspaceId, name: 'App' }],
      sessions: [{ id: traversalLoop.paneId, title: 'Bot', status: 'idle' }],
    };
    mockLiveCaps['h-sec'] = ['loops', 'loopControl', 'workMap', 'files'];
    mockClient = {
      loopRounds: jest.fn(async () => ({ protocol: 1, rounds: {}, live: null })),
    };
    mockParams = { hostId: 'h-sec', loopId: traversalLoop.id };
    useLoopsStore.setState({
      hosts: {
        'h-sec': { data: { protocol: 1, enabled: true, loops: [traversalLoop] }, loading: false, unsupported: false },
      },
    });

    let tree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        tree = renderer.create(React.createElement(LoopDetailScreen));
      });

      const findButtonByLabel = (label: string) =>
        tree!.root.findAll((node) => typeof node.props?.onPress === 'function' && node.props?.label === label)[0];

      const viewPaneBtn = findButtonByLabel(t('loop.ui.action.viewInPane'));
      expect(viewPaneBtn).toBeDefined();
      await act(async () => {
        viewPaneBtn!.props.onPress();
      });
      expect(mockRouterPush).toHaveBeenCalledWith(
        `/host/h-sec/session/${encodeURIComponent(traversalLoop.paneId)}`,
      );

      const workMapBtn = findButtonByLabel(t('loop.ui.finish.openWorkMap'));
      expect(workMapBtn).toBeDefined();
      await act(async () => {
        workMapBtn!.props.onPress();
      });
      expect(mockRouterPush).toHaveBeenCalledWith(
        `/host/h-sec/workspace/${encodeURIComponent(traversalLoop.workspaceId)}/workmap`,
      );

      const filesBtn = findButtonByLabel(t('phone.files.title'));
      expect(filesBtn).toBeDefined();
      await act(async () => {
        filesBtn!.props.onPress();
      });
      expect(mockRouterPush).toHaveBeenCalledWith(
        `/host/h-sec/workspace/${encodeURIComponent(traversalLoop.workspaceId)}/files`,
      );
    } finally {
      if (tree) await act(async () => tree!.unmount());
    }

    // Also verify PaneLoopBand encodes both hostId and loop.id.
    const bandLoop = makeLoop({
      id: '../other?p=1',
      paneId: 'p-band',
      state: 'running',
      mergedCommit: null,
    });
    useLoopsStore.setState({
      hosts: {
        'host/1': { data: { protocol: 1, enabled: true, loops: [bandLoop] }, loading: false, unsupported: false },
      },
    });
    let bandTree: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        bandTree = renderer.create(
          React.createElement(PaneLoopBand, { hostId: 'host/1', sessionId: 'p-band' }),
        );
      });
      const viewBandBtn = bandTree!.root.findAll(
        (node) => typeof node.props?.onPress === 'function' && node.props?.label === `${t('loop.ui.band.view')} →`,
      )[0];
      expect(viewBandBtn).toBeDefined();
      await act(async () => {
        viewBandBtn!.props.onPress();
      });
      expect(mockRouterPush).toHaveBeenCalledWith(
        `/host/${encodeURIComponent('host/1')}/loop/${encodeURIComponent(bandLoop.id)}`,
      );
    } finally {
      if (bandTree) await act(async () => bandTree!.unmount());
    }
  });
});
