import fs from 'node:fs';
import path from 'node:path';
import { createElement } from 'react';
import { Pressable, TextInput } from 'react-native';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { getRoutes } from 'expo-router/build/getRoutes';
import type { RouteNode } from 'expo-router/build/Route';
import { createClient, type MobileClient, type RelayChannel } from '@/api/client';
import { CAPABILITIES, type MobileLoop, type MobileLoopDraft, type MobileLoopRounds, type MobileLoops, type MobileState } from '@/api/types';
import { hasCapability, parseCapabilities } from '@/lib/capabilities';
import { resetLanguage, t } from '@/lib/i18n';
import {
  aggregateChangedFiles,
  buildMobileLoopReport,
  filterTurns,
  formatMobileLoopReportMarkdown,
  reportHeadlineKey,
} from '@/lib/loop-report';
import {
  DEFAULT_AFTER,
  activeLoopForPane,
  addCustomCriterion,
  buildMobileLoopStartPayload,
  finishStepStates,
  formFromDraft,
  loopContinues,
  loopMatches,
  loopTurns,
  offersDiscard,
  parseLoop,
  parseLoopDraft,
  toggleDraftCriterion,
  toggleLens,
} from '@/lib/loops';

let mockParams: Record<string, string> = {};
let mockClient: Partial<MobileClient> | undefined;
let mockCapabilities: string[] = ['loops', 'loopControl', 'mergeChecks', 'workMap', 'files'];
const mockRouterPush = jest.fn();
const mockRouterReplace = jest.fn();
const mockRouterBack = jest.fn();
const mockClipboardSet = jest.fn(async (_text?: string) => true);

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));

jest.mock('expo-clipboard', () => ({
  setStringAsync: (text: string) => mockClipboardSet(text),
}));

jest.mock('expo-router', () => ({
  Stack: Object.assign(() => null, { Screen: () => null }),
  router: {
    push: (...args: unknown[]) => mockRouterPush(...args),
    replace: (...args: unknown[]) => mockRouterReplace(...args),
    back: (...args: unknown[]) => mockRouterBack(...args),
    canGoBack: () => true,
  },
  useLocalSearchParams: () => mockParams,
}));

jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));

jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: () => mockCapabilities,
  useRunsAntigravity: () => true,
}));

jest.mock('@/hooks/use-now', () => ({
  useNow: () => Date.parse('2026-12-05T10:30:00Z'),
}));

jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/components/merge-checks-sheet', () => ({ MergeChecksSheet: () => null }));
jest.mock('@/components/sheets', () => ({
  ConfirmDialog: (props: { visible?: boolean; onConfirm?: () => void; title?: string }) => {
    const react = require('react');
    const native = require('react-native');
    if (!props.visible) return null;
    return react.createElement(
      native.View,
      { testID: 'confirm-dialog' },
      react.createElement(native.Text, null, props.title ?? ''),
      react.createElement(native.Pressable, { testID: 'confirm-dialog-ok', onPress: props.onConfirm }),
    );
  },
}));

jest.mock('@/store/live', () => {
  const actual = jest.requireActual('@/store/live');
  return {
    ...actual,
    useHostClient: () => mockClient,
  };
});

import { PaneLoopBand } from '@/components/loops';
import { Button } from '@/components/ui';
import { useHostsStore, type PairedHost } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { applyLoops, removeLoopRecord, useLoopsStore, type LoopsByHost } from '@/store/loops';
import LoopsTab from '../../app/(tabs)/loops';
import LoopDetailScreen from '../../app/host/[hostId]/loop/[loopId]';
import LoopCreateScreen from '../../app/host/[hostId]/loop/create';

const pairedHost: PairedHost = {
  id: 'h-mob',
  name: 'MacBook',
  serverId: 'a'.repeat(64),
  relayUrl: 'wss://relay.example.invalid',
  hostPublicKeyB64: 'AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8',
  hostId: 'host-1',
  appVersion: '0.7.1',
  pairedAt: '2026-12-01T00:00:00.000Z',
};

function makeLoop(overrides: Partial<MobileLoop> = {}): MobileLoop {
  return {
    id: 'loop-screen-1',
    paneId: 'pane-1',
    workspaceId: 'ws-1',
    workspace: 'MightyCode',
    branch: 'mighty/pane-1',
    baseBranch: 'main',
    paneOpen: true,
    bot: 'mocha',
    title: 'Build mobile loop screen',
    goal: 'Bring full desktop loop report, notes, merge finish bar, and creation flow to mobile.',
    state: 'passed',
    phase: 'done',
    criteria: [
      {
        id: 'c1',
        text: 'Mobile Jest tests pass',
        check: { kind: 'command', name: 'mobile', command: 'npm test', cwd: 'mobile' },
        level: 'L2',
        status: 'passed',
        evidence: { level: 'L2', summary: '125 passed', at: '2026-12-05T10:10:00Z', durationMs: 4200 },
      },
      {
        id: 'c2',
        text: 'Rust cargo tests pass',
        check: { kind: 'command', name: 'rust', command: 'cargo test', cwd: 'native/tauri' },
        level: 'L2',
        status: 'passed',
        evidence: { level: 'L2', summary: 'all ok', at: '2026-12-05T10:11:00Z', durationMs: 8500 },
      },
    ],
    baseline: { at: '2026-12-05T10:00:00Z', passed: ['c2'], failed: ['c1'] },
    limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      {
        n: 1,
        kind: 'build',
        runId: 'run-1',
        startedAt: '2026-12-05T10:01:00Z',
        finishedAt: '2026-12-05T10:05:00Z',
        outcome: 'failed',
        failed: ['c1'],
        flaky: ['c2'],
        changedFiles: 2,
        added: 40,
        removed: 5,
        costUsd: 0.25,
      },
      {
        n: 2,
        kind: 'repair',
        runId: 'run-2',
        startedAt: '2026-12-05T10:06:00Z',
        finishedAt: '2026-12-05T10:10:00Z',
        outcome: 'passed',
        failed: [],
        flaky: ['c2'],
        changedFiles: 1,
        added: 12,
        removed: 2,
        costUsd: 0.15,
      },
    ],
    improvements: [
      {
        round: 1,
        lens: 'ux',
        runId: 'run-imp-1',
        startedAt: '2026-12-05T10:12:00Z',
        finishedAt: '2026-12-05T10:14:00Z',
        outcome: 'kept',
        changedFiles: 1,
        added: 10,
        removed: 3,
        costUsd: 0.08,
      },
      {
        round: 1,
        lens: 'security',
        runId: 'run-imp-2',
        startedAt: '2026-12-05T10:15:00Z',
        finishedAt: '2026-12-05T10:16:00Z',
        outcome: 'reverted',
        changedFiles: 1,
        added: 5,
        removed: 5,
        costUsd: 0.04,
      },
    ],
    judgements: [
      {
        at: '2026-12-05T10:11:30Z',
        verdict: 'met',
        reason: 'Mobile loop screen matches desktop report and actions.',
        agent: 'codex',
        model: 'gpt-5',
        costUsd: 0.05,
      },
    ],
    guard: {
      protectedFiles: 12,
      touched: [],
      testsAtStart: 100,
      testsNow: 112,
      skipsAdded: 0,
      flags: [],
    },
    requireNewTest: true,
    costUsd: 0.57,
    startedAt: '2026-12-05T10:00:00Z',
    finishedAt: '2026-12-05T10:16:00Z',
    activeMinutes: 16,
    stopReason: 'passed',
    baseCommit: '1234567890abcdef',
    ...overrides,
  };
}

function makeRounds(): MobileLoopRounds {
  return {
    protocol: 1,
    rounds: {
      'run-1': {
        runId: 'run-1',
        asked: 'Build mobile loop screen',
        plan: [{ text: 'Add KPI cards', status: 'completed', files: 2 }],
        said: [{ at: '2026-12-05T10:02:00Z', text: 'Implementing report model' }],
        uses: { edit: 4, read: 6 },
        helpers: [],
        answer: 'Initial mobile report built.',
        files: [
          { path: 'mobile/src/lib/loop-report.ts', status: 'A', added: 30, removed: 0 },
          { path: 'mobile/src/tmp.ts', status: 'A', added: 10, removed: 0 },
        ],
        more: 0,
        checks: [{ id: 'c1', passed: false, summary: '1 failed', durationMs: 2000 }],
        live: false,
      },
      'run-2': {
        runId: 'run-2',
        asked: 'Repair c1',
        plan: [{ text: 'Fix edge case', status: 'completed', files: 1 }],
        said: [],
        uses: { edit: 1 },
        helpers: [],
        answer: '## Completed\nAll mobile loop screen features are ready and verified.',
        files: [
          { path: 'mobile/src/lib/loop-report.ts', status: 'M', added: 12, removed: 2 },
          { path: 'mobile/src/tmp.ts', status: 'D', added: 0, removed: 10 },
        ],
        more: 0,
        checks: [{ id: 'c1', passed: true, summary: '125 passed', durationMs: 4200 }],
        live: false,
      },
      'run-imp-1': {
        runId: 'run-imp-1',
        asked: 'Improve UX',
        plan: [],
        said: [],
        uses: { edit: 1 },
        helpers: [],
        answer: 'Polished turn strip spacing and contrast.',
        files: [{ path: 'mobile/app/host/[hostId]/loop/[loopId].tsx', status: 'M', added: 10, removed: 3 }],
        more: 0,
        checks: [],
        live: false,
      },
      'run-imp-2': {
        runId: 'run-imp-2',
        asked: 'Improve security',
        plan: [],
        said: [],
        uses: { edit: 1 },
        helpers: [],
        answer: 'Reverted attempt.',
        files: [{ path: 'mobile/src/reverted-only.ts', status: 'M', added: 5, removed: 5 }],
        more: 0,
        checks: [],
        live: false,
      },
    },
    live: null,
  };
}

function makeHostState(overrides: Partial<MobileState> = {}): MobileState {
  return {
    protocol: 1,
    revision: 1,
    loopsRevision: 1,
    hostName: 'MacBook',
    workspaces: [{ id: 'ws-1', name: 'MightyCode', path: '/repo' }],
    sessions: [
      {
        id: 'pane-1',
        workspaceId: 'ws-1',
        title: 'Loop · Build mobile loop screen',
        kind: 'claude',
        provider: 'claude',
        model: 'sonnet',
        status: 'completed',
        revision: 1,
        updatedAt: '2026-12-05T10:16:00Z',
        pendingPermissions: 0,
        pendingQuestions: 0,
        queued: 0,
        terminal: false,
        worktree: {
          branch: 'mighty/pane-1',
          base: 'main',
          port: 4100,
          ahead: 2,
          behind: 0,
          changed: 1,
          conflict: false,
          busy: false,
        },
      },
    ],
    ...overrides,
  };
}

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
  await Promise.resolve();
}

beforeAll(() => resetLanguage('ko'));
afterAll(() => resetLanguage());

beforeEach(() => {
  mockParams = {};
  mockClient = undefined;
  mockCapabilities = ['loops', 'loopControl', 'mergeChecks', 'workMap', 'files'];
  mockRouterPush.mockClear();
  mockRouterReplace.mockClear();
  mockRouterBack.mockClear();
  mockClipboardSet.mockClear();
  useLoopsStore.setState({ hosts: {} });
  useLiveStore.setState({
    states: { 'h-mob': makeHostState() },
    details: {},
    detailReceivedAt: {},
    capabilities: { 'h-mob': ['loops', 'loopControl', 'mergeChecks', 'workMap', 'files'] },
    hostIdentity: {},
    commands: {},
  });
  useHostsStore.setState({ hosts: [pairedHost], loaded: true });
});

describe('mobile loop control API, store, and create-form rules', () => {
  it('advertises loopControl capability and calls note, forget, draft, and start endpoints', async () => {
    expect(CAPABILITIES).toContain('loopControl');
    const parsed = parseCapabilities({ capabilities: ['loops', 'loopControl'] });
    expect(hasCapability(parsed, 'loopControl')).toBe(true);

    const calls: { method: string; path: string; body?: unknown }[] = [];
    const channel: RelayChannel = {
      request: (method, reqPath, body) => {
        calls.push({ method, path: reqPath, body });
        return Promise.resolve({ status: 200, body: { protocol: 1, forgotten: true } });
      },
      onNotify: () => () => undefined,
    };
    const client = createClient(channel);
    await client.loopAddNote('loop/1', 'Keep dark contrast');
    await client.loopForget('loop/1');
    await client.loopForget('loop-2', true);
    await client.loopDraft('ws-1', 'Ship feature');
    await client.loopStart({
      workspaceId: 'ws-1',
      agent: 'claude',
      goal: 'Ship feature',
      criteria: [
        {
          id: 'c1',
          text: 'Tests',
          check: { kind: 'command', command: 'npm test', cwd: null },
          level: 'L2',
          status: 'pending',
          evidence: null,
        },
      ],
      limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
      improve: { lenses: ['ux'], rounds: 1 },
      judge: 'auto',
    });

    expect(calls.map((c) => [c.method, c.path, c.body])).toEqual([
      ['POST', '/m1/loops/loop%2F1/note', { text: 'Keep dark contrast' }],
      ['POST', '/m1/loops/loop%2F1/forget', {}],
      ['POST', '/m1/loops/loop-2/forget', { discard: true }],
      ['POST', '/m1/loops/draft', { workspaceId: 'ws-1', goal: 'Ship feature' }],
      [
        'POST',
        '/m1/loops/start',
        expect.objectContaining({ workspaceId: 'ws-1', agent: 'claude', goal: 'Ship feature' }),
      ],
    ]);
  });

  it('removes forgotten loops from store and validates create-sheet form & helpers', () => {
    let store: LoopsByHost = {};
    const l1 = makeLoop({ id: 'l1' });
    const l2 = makeLoop({ id: 'l2', state: 'running', paneId: 'pane-2' });
    store = applyLoops(store, 'h-mob', { protocol: 1, enabled: true, loops: [l1, l2] }, 1);
    store = removeLoopRecord(store, 'h-mob', 'l1');
    expect(store['h-mob']?.data?.loops.map((l) => l.id)).toEqual(['l2']);

    expect(activeLoopForPane([l1, l2], 'pane-2')?.id).toBe('l2');
    expect(activeLoopForPane([l1, l2], 'pane-1')).toBeUndefined();
    expect(loopMatches(l1, 'mocha')).toBe(true);
    expect(loopMatches(l1, 'unmatched-xyz')).toBe(false);
    expect(loopContinues(makeLoop({ state: 'stopped', stopReason: 'person' }), true)).toBe(true);
    expect(loopContinues(makeLoop({ state: 'stopped', stopReason: 'person' }), false)).toBe(false);
    // MC-456 parity: a loop out of rounds runs again (다시 돌리기).
    expect(loopContinues(makeLoop({ state: 'failed', stopReason: 'maxIterations' }), true)).toBe(true);
    expect(loopContinues(makeLoop({ state: 'failed', stopReason: 'sameFailure' }), true)).toBe(false);
    expect(offersDiscard(makeLoop({ state: 'passed', mergedCommit: null }), true)).toBe(true);
    expect(offersDiscard(makeLoop({ state: 'passed', mergedCommit: 'abc12345' }), true)).toBe(false);

    // Mutually exclusive finish bar step states
    expect(finishStepStates(true, true, false)).toEqual({ merge: 'now', release: 'later', close: 'later' });
    expect(finishStepStates(false, true, false)).toEqual({ merge: 'done', release: 'now', close: 'later' });
    expect(finishStepStates(false, true, true)).toEqual({ merge: 'done', release: 'done', close: 'now' });
    expect(finishStepStates(false, false, false)).toEqual({ merge: 'done', release: null, close: 'now' });

    // Create form validation and custom criteria
    const draft: MobileLoopDraft = parseLoopDraft({
      id: 'draft-1',
      workspaceId: 'ws-1',
      goal: '',
      criteria: [
        { id: 'c1', text: 'Unit tests', check: { kind: 'command', command: 'npm test' }, level: 'L2', status: 'pending' },
        { id: 'c2', text: 'Lint', check: { kind: 'command', command: 'npm run lint' }, level: 'L1', status: 'pending' },
      ],
      limits: { maxIterations: 8, maxMinutes: 120, maxCostUsd: 5 },
    });
    let form = formFromDraft(draft, 'Add mobile loop UI');
    expect(form.criteria[0]?.enabled).toBe(true);
    expect(form.criteria[1]?.enabled).toBe(false);
    expect(addCustomCriterion(form, { description: '', command: 'npm test', folder: '../escape' })).toEqual({
      ok: false,
      errorKey: 'loop.ui.create.folderInvalid',
    });
    const added = addCustomCriterion(form, { description: 'Mobile tests', command: 'npm test', folder: 'mobile' });
    expect(added.ok).toBe(true);
    if (added.ok) form = added.form;
    form = toggleDraftCriterion(form, 'c2');
    const after = toggleLens(DEFAULT_AFTER, 'performance');
    const built = buildMobileLoopStartPayload({ workspaceId: 'ws-1', agent: 'codex' }, form, after);
    expect(built.ok).toBe(true);
    if (built.ok) {
      expect(built.payload.criteria).toHaveLength(3);
      expect(built.payload.improve?.lenses).toEqual(['security', 'correctness', 'ux']);
    }
  });
});

describe('mobile loop report model and safe Markdown export', () => {
  it('builds desktop-parity report summary, deduplicates files, filters turns, and exports sanitized Markdown', () => {
    const loop = makeLoop();
    const rounds = makeRounds();
    const report = buildMobileLoopReport(loop, rounds, true);

    expect(report.headlineKey).toBe('loop.ui.report.headline.passedReview');
    expect(reportHeadlineKey(makeLoop({ state: 'passed', mergedCommit: 'deadbeef' }), 'merged')).toBe(
      'loop.ui.report.headline.passedMerged',
    );
    expect(
      reportHeadlineKey(
        makeLoop({
          state: 'failed',
          stopReason: 'maxIterations',
          judgements: [{ at: '2026-12-05T10:10:00Z', verdict: 'notMet', reason: 'missing', costUsd: 0.05 }],
        }),
        null,
      ),
    ).toBe('loop.ui.report.headline.failedJudge');

    // Reverted improvement files are excluded; tmp.ts added then deleted cancels out; loop-report.ts merged across 2 turns.
    const agg = aggregateChangedFiles(loopTurns(loop).turns, rounds);
    expect(agg.files).toBe(2);
    expect(agg.uniqueFiles.map((f) => f.path)).toEqual([
      'mobile/src/lib/loop-report.ts',
      'mobile/app/host/[hostId]/loop/[loopId].tsx',
    ]);
    expect(agg.uniqueFiles[0]?.turnKeys).toEqual(['i1', 'i2']);
    expect(agg.added).toBe(52);
    expect(agg.removed).toBe(5);

    expect(report.criteria.newTestAdded).toBe(true);
    expect(report.criteria.newTestCount).toBe(12);
    expect(report.flakyCriteriaIds.has('c2')).toBe(true);
    expect(report.improvements.kept).toBe(1);
    expect(report.improvements.reverted).toBe(1);
    expect(report.issueTurnCount).toBe(3); // i1 failed, i2 flaky, security reverted
    expect(filterTurns(report.turns, 'improvements')).toHaveLength(2);
    expect(filterTurns(report.turns, 'issues')).toHaveLength(3);

    // Safe Markdown export closes unclosed code fences, escapes closable HTML, and strips Bidi overrides.
    const hostileLoop = makeLoop({
      title: 'Safe\u202ETitle',
      goal: 'Goal\n<script>alert(1)</script>\n```ts\nconst x = 1;',
      agentNotes: [{ id: 'n1', at: '2026-12-05T10:05:00Z', from: '@qa', text: 'Check dark mode', delivered: true }],
    });
    const md = formatMobileLoopReportMarkdown(hostileLoop, rounds, t, {
      now: Date.parse('2026-12-05T10:20:00Z'),
      paneOpen: true,
    });
    expect(md).toContain('# SafeTitle');
    expect(md).not.toContain('\u202E');
    expect(md).toContain('\\<script>alert(1)</script>');
    expect(md).toContain('```');
    expect(md).toContain('mobile/src/lib/loop-report.ts');
    expect(md).toContain('@qa');
  });
});

describe('mobile loop screens: LoopDetailScreen, LoopCreateScreen, PaneLoopBand, and LoopsTab', () => {
  it('renders full LoopDetailScreen report, copies Markdown, sends notes, and runs finish bar merge & close', async () => {
    const runningLoop = makeLoop({ state: 'running', phase: 'build', finishedAt: null, stopReason: null });
    const noteReply = makeLoop({
      state: 'running',
      phase: 'build',
      finishedAt: null,
      stopReason: null,
      agentNotes: [{ id: 'n1', at: '2026-12-05T10:15:00Z', from: 'user', text: 'Also add search', delivered: false }],
    });
    let serverLoops: MobileLoop[] = [runningLoop];
    const addNoteFn = jest.fn(async () => {
      serverLoops = [noteReply];
      return noteReply;
    });
    const paneWorktreeFn = jest.fn(async () => ({ protocol: 1, done: true, message: 'Merged' }));
    const forgetFn = jest.fn(async () => {
      serverLoops = [];
      return { forgotten: true, id: runningLoop.id };
    });

    mockClient = {
      loops: jest.fn(async () => ({ protocol: 1, enabled: true, loops: serverLoops })),
      loopRounds: jest.fn(async () => makeRounds()),
      loopAddNote: addNoteFn,
      paneWorktree: paneWorktreeFn,
      loopForget: forgetFn,
    };
    useLoopsStore.getState().apply('h-mob', { protocol: 1, enabled: true, loops: [runningLoop] }, 1);
    mockParams = { hostId: 'h-mob', loopId: runningLoop.id };

    let renderer: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        renderer = TestRenderer.create(createElement(LoopDetailScreen));
        await flush();
      });

      const text = collectText(renderer!);
      expect(text).toContain(t('loop.ui.report.headline.running'));
      expect(text).toContain(t('loop.ui.report.criteriaTitle'));
      expect(text).toContain(t('loop.ui.criteria.passedAtStart'));
      expect(text).toContain(t('loop.ui.report.filesTitle'));
      expect(text).toContain(t('loop.ui.report.timelineTitle'));

      // Copy report as Markdown
      const copyBtn = renderer!.root
        .findAllByType(Button)
        .find((btn) => btn.props.label === t('loop.ui.report.copy'));
      expect(copyBtn).toBeDefined();
      await act(async () => {
        copyBtn!.props.onPress();
        await flush();
      });
      expect(mockClipboardSet).toHaveBeenCalledWith(expect.stringContaining('# Build mobile loop screen'));

      // Send a non-interrupting status note on the running loop
      const noteInput = renderer!.root.findByProps({ testID: 'loop-note-input' });
      await act(async () => {
        noteInput.props.onChangeText('Also add search');
      });
      const sendNoteBtn = renderer!.root
        .findAllByType(Button)
        .find((btn) => btn.props.label === t('loop.ui.notes.send'));
      await act(async () => {
        sendNoteBtn!.props.onPress();
        await flush();
      });
      expect(addNoteFn).toHaveBeenCalledWith(runningLoop.id, 'Also add search');
      expect(collectText(renderer!)).toContain('Also add search');

      // Transition loop to passed (awaiting merge) -> FinishBar offers commitMerge
      const passedLoop = makeLoop({ state: 'passed', mergedCommit: null });
      await act(async () => {
        useLoopsStore.getState().apply('h-mob', { protocol: 1, enabled: true, loops: [passedLoop] }, 2);
        await flush();
      });
      const passedText = collectText(renderer!);
      expect(passedText).toContain(t('loop.ui.final.title'));
      expect(passedText).toContain(t('loop.ui.finish.stepMerge'));
      expect(passedText).toContain(t('loop.ui.finish.stepRelease'));

      const mergeBtn = renderer!.root
        .findAllByType(Button)
        .find((btn) => btn.props.label === t('loop.ui.detail.commitMerge'));
      expect(mergeBtn).toBeDefined();
      await act(async () => {
        mergeBtn!.props.onPress();
        await flush();
      });
      expect(paneWorktreeFn).toHaveBeenCalledWith('pane-1', 'commitMerge', undefined, false);

      // Transition loop to merged -> FinishBar offers Work Map handoff + Close Loop (forget)
      const mergedLoop = makeLoop({ state: 'passed', mergedCommit: 'abc12345ff', mergedBaseBranch: 'develop' });
      await act(async () => {
        useLoopsStore.getState().apply('h-mob', { protocol: 1, enabled: true, loops: [mergedLoop] }, 3);
        await flush();
      });
      expect(collectText(renderer!)).toContain('develop');

      const closeBtn = renderer!.root
        .findAllByType(Button)
        .find((btn) => btn.props.label === t('loop.ui.detail.closeLoop'));
      expect(closeBtn).toBeDefined();
      await act(async () => {
        closeBtn!.props.onPress();
      });
      const okBtn = renderer!.root.findByProps({ testID: 'confirm-dialog-ok' });
      await act(async () => {
        okBtn.props.onPress();
        await flush();
      });
      expect(forgetFn).toHaveBeenCalledWith(mergedLoop.id, false);
      // MC-249: the host completes the loop; the phone keeps the record (it moves to the 완료 group on the next refresh).
      expect(useLoopsStore.getState().hosts['h-mob']?.data?.loops).toHaveLength(1);
    } finally {
      act(() => {
        renderer?.unmount();
      });
    }
  });

  it('shows a loop from a connected computer as last seen, named with that computer, without controls (MC-293)', async () => {
    const remoteLoop = makeLoop({
      id: 'remote:conn-1:far-1',
      state: 'running',
      phase: 'build',
      finishedAt: null,
      stopReason: null,
      paneOpen: false,
      computer: 'studio-pc',
      readOnly: true,
    });
    const roundsFn = jest.fn(async () => makeRounds());
    mockClient = {
      loops: jest.fn(async () => ({ protocol: 1, enabled: true, loops: [remoteLoop] })),
      loopRounds: roundsFn,
    };
    useLoopsStore.getState().apply('h-mob', { protocol: 1, enabled: true, loops: [remoteLoop] }, 1);
    mockParams = { hostId: 'h-mob', loopId: remoteLoop.id };

    let renderer: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        renderer = TestRenderer.create(createElement(LoopDetailScreen));
        await flush();
      });
      expect(collectText(renderer!)).toContain(t('phone.loops.remoteReadOnly', { computer: 'studio-pc' }));
      const labels = renderer!.root.findAllByType(Button).map((btn) => btn.props.label);
      expect(labels).toContain(t('loop.ui.report.copy'));
      expect(labels).not.toContain(t('loop.ui.action.pause'));
      expect(labels).not.toContain(t('loop.ui.action.stop'));
      expect(labels).not.toContain(t('loop.ui.notes.send'));
      expect(roundsFn).not.toHaveBeenCalled();
    } finally {
      act(() => {
        renderer?.unmount();
      });
    }
  });

  it('drafts criteria, starts a loop in LoopCreateScreen, and registers the route above tabs', async () => {
    const appDir = path.join(__dirname, '..', '..', 'app');
    const files: string[] = [];
    const walk = (dir: string, prefix = '.') => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const rel = `${prefix}/${entry.name}`;
        if (entry.isDirectory()) walk(path.join(dir, entry.name), rel);
        else if (/\.tsx?$/.test(entry.name)) files.push(rel);
      }
    };
    walk(appDir);
    const load = Object.assign(() => ({ default: () => null }), {
      keys: () => files,
      resolve: (k: string) => k,
      id: 'app',
    });
    const root = getRoutes(load as never, {
      internal_stripLoadRoute: true,
      platform: 'ios',
      skipGenerated: true,
    } as never) as RouteNode;
    expect(root.children.map((child) => child.route)).toContain('host/[hostId]/loop/create');

    const startedLoop = makeLoop({ id: 'loop-new-99', state: 'running', title: 'New mobile loop' });
    const draftFn = jest.fn(async () => ({
      id: 'draft-1',
      workspaceId: 'ws-1',
      goal: '',
      criteria: [
        {
          id: 'c1',
          text: 'Tests pass',
          check: { kind: 'command', command: 'npm test', cwd: null },
          level: 'L2',
          status: 'pending' as const,
          evidence: null,
        },
      ],
      limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
    }));
    const startFn = jest.fn(async () => startedLoop);
    mockClient = { loopDraft: draftFn, loopStart: startFn };
    mockParams = { hostId: 'h-mob' };

    let renderer: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        renderer = TestRenderer.create(createElement(LoopCreateScreen));
        await flush();
      });
      expect(draftFn).toHaveBeenCalledWith('ws-1', '', expect.any(Object));

      const goalInput = renderer!.root.findByProps({ testID: 'loop-create-goal' });
      await act(async () => {
        goalInput.props.onChangeText('Ship mobile loop UI');
      });
      const startBtn = renderer!.root
        .findAllByType(Button)
        .find((btn) => btn.props.label === t('loop.ui.create.start'));
      expect(startBtn).toBeDefined();
      await act(async () => {
        startBtn!.props.onPress();
        await flush();
      });
      expect(startFn).toHaveBeenCalledWith(
        expect.objectContaining({
          workspaceId: 'ws-1',
          goal: 'Ship mobile loop UI',
          criteria: [expect.objectContaining({ id: 'c1' })],
        }),
      );
      expect(mockRouterReplace).toHaveBeenCalledWith('/host/h-mob/loop/loop-new-99');
    } finally {
      act(() => {
        renderer?.unmount();
      });
    }
  });

  it('renders PaneLoopBand for an active loop pane and supports search & Start Loop in the 루프 tab', async () => {
    const running = makeLoop({ id: 'l-run', paneId: 'pane-1', state: 'running', title: 'Fix auth' });
    const passed = makeLoop({ id: 'l-done', paneId: 'pane-2', state: 'passed', title: 'Polish CSS' });
    useLoopsStore.getState().apply('h-mob', { protocol: 1, enabled: true, loops: [running, passed] }, 1);
    mockParams = { view: 'loops' };

    let bandRenderer: ReactTestRenderer | undefined;
    let tabRenderer: ReactTestRenderer | undefined;
    try {
      await act(async () => {
        bandRenderer = TestRenderer.create(createElement(PaneLoopBand, { hostId: 'h-mob', sessionId: 'pane-1' }));
      });
      const bandText = collectText(bandRenderer!);
      expect(bandText).toContain('Fix auth');
      expect(bandText).toContain(t('loop.ui.band.view'));
      const viewBtn = bandRenderer!.root
        .findAllByType(Button)
        .find((btn) => btn.props.label === `${t('loop.ui.band.view')} →`);
      act(() => {
        viewBtn!.props.onPress();
      });
      expect(mockRouterPush).toHaveBeenCalledWith('/host/h-mob/loop/l-run');

      await act(async () => {
        tabRenderer = TestRenderer.create(createElement(LoopsTab));
        await flush();
      });
      expect(collectText(tabRenderer!)).toContain('Fix auth');
      expect(collectText(tabRenderer!)).toContain('Polish CSS');

      // Search filters down to matching loop
      const searchInput = tabRenderer!.root.findByProps({ testID: 'loops-search-input' });
      await act(async () => {
        searchInput.props.onChangeText('Polish');
      });
      const filteredText = collectText(tabRenderer!);
      expect(filteredText).toContain('Polish CSS');
      expect(filteredText).not.toContain('Fix auth');

      // Start Loop button navigates to the mobile create screen
      const startLoopBtn = tabRenderer!.root
        .findAllByType(Button)
        .find((btn) => btn.props.label === `+ ${t('loop.ui.startButton')}`);
      expect(startLoopBtn).toBeDefined();
      act(() => {
        startLoopBtn!.props.onPress();
      });
      expect(mockRouterPush).toHaveBeenCalledWith('/host/h-mob/loop/create');

      // Also ensure parseLoop extracts baseBranch
      const parsed = parseLoop({ ...running, baseBranch: 'release/0.7' });
      expect(parsed?.baseBranch).toBe('release/0.7');
      expect(Pressable).toBeDefined();
      expect(TextInput).toBeDefined();
    } finally {
      act(() => {
        bandRenderer?.unmount();
        tabRenderer?.unmount();
      });
    }
  });
});
