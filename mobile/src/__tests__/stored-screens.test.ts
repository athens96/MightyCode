import { createElement, Fragment, type ComponentType, type ReactNode } from 'react';
import { Text } from 'react-native';
import TestRenderer, { act, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import { router } from 'expo-router';
import type { MobileBots, MobileLoops, MobilePermission, MobileSessionDetail, MobileSessionSummary, MobileState } from '@/api/types';
import { parseBots } from '@/lib/bots';
import { resetLanguage, t } from '@/lib/i18n';
import { parseLoops } from '@/lib/loops';

/**
 * MC-545: the screens before the computer has answered. The client is there and the live capabilities are known in these tests, as
 * in the moment between a tunnel opening and its first answers: only that the data is the stored one keeps a command from going.
 */

let mockCurrent = false;
let mockBotReads: ((bots: MobileBots) => void)[] = [];
let mockApprovalReplies: ((answer: { note: string }) => void)[] = [];
let mockParams: Record<string, string> = {};
/** Every call a screen made on the client, by name. */
let mockCalls: string[] = [];
const mockClient = new Proxy({} as Record<string, unknown>, {
  get: (_, name) => (...args: unknown[]) => {
    mockCalls.push(String(name));
    if (name === 'onNotify' || name === 'onStateChange') return () => undefined;
    if (name === 'bots') return new Promise<MobileBots>((resolve) => mockBotReads.push(resolve));
    if (name === 'botApproval') return new Promise<{ note: string }>((resolve) => mockApprovalReplies.push(resolve));
    void args;
    return new Promise(() => undefined);
  },
});

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));
jest.mock('expo-router', () => {
  const React = require('react') as typeof import('react');
  return {
    Stack: Object.assign(() => null, { Screen: () => null }),
    router: { push: jest.fn(), back: jest.fn(), replace: jest.fn(), canGoBack: () => true },
    useLocalSearchParams: () => mockParams,
    useFocusEffect: (effect: () => void | (() => void)) => {
      React.useEffect(effect, [effect]);
    },
  };
});
jest.mock('expo-router/react-navigation', () => ({ useHeaderHeight: () => 56 }));
jest.mock('@/hooks/use-pane-up-back', () => ({ usePaneUpBack: () => undefined }));
jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));
jest.mock('react-native-gesture-handler', () => {
  const chain = (): unknown => new Proxy({}, { get: () => () => chain() });
  return { Gesture: { Pan: () => chain() }, GestureDetector: ({ children }: { children: ReactNode }) => children };
});
jest.mock('@/hooks/use-capabilities', () => ({
  useCapabilities: () => [
    'mighty', 'files', 'pane', 'history', 'bots', 'queue', 'queueEdit', 'settings', 'commands', 'savedPrompts', 'attachments', 'submit-mode', 'loops', 'loopControl',
  ],
  useRunsAntigravity: () => true,
}));
jest.mock('@/hooks/use-long-poll', () => ({
  useLongPoll: () => ({ current: mockCurrent, loading: !mockCurrent, error: undefined, needsRepair: false, refresh: jest.fn() }),
}));
jest.mock('@/lib/push/runtime', () => ({ pushViewing: { enter: jest.fn(), leave: jest.fn() } }));
jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/store/live', () => ({ ...jest.requireActual('@/store/live'), useHostClient: () => mockClient }));

import { ApprovalCard, PauseAllCard } from '@/components/bots';
import { BotsPoller } from '@/components/bots-poller';
import { Button } from '@/components/ui';
import { QuestionnaireCard } from '@/components/questionnaire-card';
import { NewSessionSheet } from '@/components/new-session-sheet';
import { SessionRow } from '@/components/session-card';
import { TerminalPromptCard } from '@/components/terminal-prompt-card';
import { useBotsStore } from '@/store/bots';
import { useDashboardStore } from '@/store/dashboard';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useLoopsStore } from '@/store/loops';
import { useStoredStore } from '@/store/stored';
import DashboardTab from '../../app/(tabs)/index';
import AlertsTab from '../../app/(tabs)/alerts';
import BotsTab from '../../app/(tabs)/bots';
import LoopsTab from '../../app/(tabs)/loops';
import BotScreen from '../../app/host/[hostId]/bot/[botId]';
import HostScreen from '../../app/host/[hostId]/index';
import LoopScreen from '../../app/host/[hostId]/loop/[loopId]';
import SessionScreen from '../../app/host/[hostId]/session/[sessionId]';

const HOST = 'mac';
const PANE = 'pane-1';
/** The last run was an hour ago. */
const RECEIVED = Date.parse('2026-12-25T02:00:00Z');
const NOW = RECEIVED + 60 * 60 * 1000;

const session: MobileSessionSummary = {
  id: PANE, workspaceId: 'w1', title: 'Fix the login', kind: 'claude', provider: 'claude', model: 'opus', status: 'running',
  revision: 9, terminal: false, pendingPermissions: 0, pendingQuestions: 0, queued: 0, updatedAt: '2026-12-25T01:59:00Z',
};
const state: MobileState = {
  protocol: 1, revision: 50, hostName: 'Studio Mac', workspaces: [{ id: 'w1', name: 'App', path: '/app' }], sessions: [session],
};
const detail: MobileSessionDetail = {
  protocol: 1, revision: 90, session, permissions: [], queued: [{ id: 'q1', text: 'then the tests' }],
  entries: [{ id: 'old', kind: 'assistant', text: 'Stored answer', timestamp: '2026-12-25T01:59:00Z', provider: 'claude' }],
};
const bots: MobileBots = parseBots({
  protocol: 1,
  bots: [{ id: 'b1', handle: 'kong', name: 'Kong', state: 'idle', home: { recent: [], metrics: [] } }],
  reports: [],
  approvals: [],
});
const loops: MobileLoops = parseLoops({
  protocol: 1,
  enabled: true,
  loops: [{
    id: 'l1', paneId: PANE, workspaceId: 'w1', title: 'Make it green', goal: 'All green', state: 'running', phase: 'building',
    startedAt: '2026-12-25T01:00:00Z', criteria: [], iterations: [], limits: { maxIterations: 5, maxMinutes: 60 },
  }],
});

let renderer: ReactTestRenderer | undefined;

function show(Screen: ComponentType<never>, props: Record<string, unknown> = {}): ReactTestInstance {
  act(() => {
    renderer = TestRenderer.create(createElement(Screen as ComponentType<Record<string, unknown>>, props));
  });
  return renderer!.root;
}

const texts = (root: ReactTestInstance): string =>
  root.findAllByType(Text).map((node) => [node.props.children].flat(4).filter((part) => typeof part !== 'object').join('')).join('\n');
const notes = (root: ReactTestInstance): number =>
  root.findAll((node) => node.props.testID === 'stored-note' && node.type === Text).length;
/** The pressable things that are on, by what they are called. */
const enabled = (root: ReactTestInstance): string[] =>
  root
    .findAll((node) => typeof node.props.onPress === 'function' && node.props.disabled !== true && node.props.accessibilityRole === 'button')
    .map((node) => String(node.props.accessibilityLabel ?? node.props.label ?? ''));

/** What only reads, and may run while the stored data is up: it is what brings the live one. */
const READS = ['onNotify', 'onStateChange', 'commands', 'savedPrompts', 'session', 'state', 'bots', 'loops', 'loopRounds'];
const commandsSent = (): string[] => mockCalls.filter((name) => !READS.includes(name));

/** Presses everything on the screen, whether it is drawn as off or not. */
async function pressEverything(root: ReactTestInstance): Promise<void> {
  // Taken before the first press: one press can take the others' controls off the screen.
  const presses = root
    .findAll((item) => typeof item.props.onPress === 'function' && typeof item.type !== 'string')
    .map((node) => node.props.onPress as () => void);
  // Let clipboard and workspace mute updates settle without waiting on an open host request.
  for (const press of presses) await act(async () => { press(); });
}

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());
beforeEach(() => {
  jest.useFakeTimers({ now: NOW });
  mockCalls = [];
  mockCurrent = false;
  mockBotReads = [];
  mockApprovalReplies = [];
  jest.mocked(router.push).mockClear();
  useDashboardStore.setState({ polls: {} });
  mockParams = { hostId: HOST, sessionId: PANE, botId: 'b1', loopId: 'l1' };
  const paired = {
    id: HOST, name: 'Mac', serverId: 's', relayUrl: 'wss://relay.test', hostPublicKeyB64: 'k', hostId: 'h', appVersion: '0.8.12',
    pairedAt: '2026-12-01T00:00:00Z',
  };
  useHostsStore.setState({ hosts: [paired], keys: {}, tokens: { [HOST]: 'token' }, loaded: true, status: {} });
  useLiveStore.setState({ states: {}, details: {}, detailReceivedAt: {}, capabilities: {}, hostIdentity: {}, commands: {} });
  useBotsStore.setState({ hosts: {} });
  useLoopsStore.setState({ hosts: {} });
  const kept = <T,>(data: T) => ({ [HOST]: { data, receivedAt: RECEIVED } });
  useStoredStore.setState({ info: {}, state: kept(state), bots: kept(bots), loops: kept(loops), details: {} });
  useStoredStore.getState().putDetail(HOST, PANE, { data: detail, receivedAt: RECEIVED });
});
afterEach(async () => {
  await act(async () => renderer?.unmount());
  renderer = undefined;
  jest.useRealTimers();
});

describe('screens with stored data (MC-545)', () => {
  it.each<[string, ComponentType<never>, string]>([
    ['the dashboard', DashboardTab, 'Fix the login'],
    ['the computer', HostScreen, 'Fix the login'],
    ['the bots', BotsTab, 'kong'],
    ['the loops', LoopsTab, 'Make it green'],
    ['a bot', BotScreen as ComponentType<never>, 'kong'],
    ['a loop', LoopScreen, 'Make it green'],
    ['a conversation', SessionScreen, 'then the tests'],
  ])('shows %s with one note of when it was received, and sends no command from it', async (_, Screen, content) => {
    const root = show(Screen);
    expect(texts(root)).toContain(content);
    expect(notes(root)).toBe(1);
    expect(texts(root)).toContain('Stored data');
    await pressEverything(root);
    expect(commandsSent()).toEqual([]);
  });

  it('says in the alerts that a list is stored', () => {
    useStoredStore.setState({ state: { [HOST]: { data: { ...state, sessions: [{ ...session, status: 'completed' }] }, receivedAt: RECEIVED } } });
    const root = show(AlertsTab);
    expect(texts(root)).toContain('Fix the login');
    expect(notes(root)).toBe(1);
  });

  it('opens a stored pane, and offers no new pane and no files until the computer answers', () => {
    const root = show(HostScreen);
    const files = t('phone.files.openLabel', { name: 'App' });
    expect(enabled(root)).not.toContain(files);
    expect(root.findAllByType(SessionRow)).toHaveLength(1);
    act(() => useLiveStore.getState().applyState(HOST, { ...state, revision: 2 }));
    expect(enabled(root)).toContain(files);
    expect(notes(root)).toBe(0);
    expect(root.findAllByType(NewSessionSheet)).toHaveLength(1);
  });

  it('counts no stored pane as running now', () => {
    const root = show(DashboardTab);
    const running = t('phone.dashboard.stat.running');
    expect(root.findAll((node) => node.props.accessibilityLabel === t('phone.dashboard.statLabel', { label: running, count: '–' })).length).toBeGreaterThan(0);
  });

  it('lets a draft be written in a stored conversation and sends it only once the computer answered', () => {
    const root = show(SessionScreen);
    const input = () => root.findAll((node) => node.props.testID === 'composer-input' && typeof node.type !== 'string')[0]!;
    const send = () => root.findAll((node) => node.props.accessibilityLabel === t('phone.composer.send') && node.props.onPress)[0]!;
    expect(input().props.editable).toBe(true);
    act(() => input().props.onChangeText('and the docs'));
    expect(input().props.value).toBe('and the docs');
    expect(send().props.disabled).toBe(true);
    act(() => send().props.onPress());
    expect(commandsSent()).toEqual([]);
    // The stored pane says it runs; nobody knows that now, so there is no stop.
    expect(root.findAll((node) => node.props.accessibilityLabel === t('phone.composer.stop'))).toHaveLength(0);

    act(() => {
      useLiveStore.getState().applyDetail(HOST, PANE, { ...detail, revision: 3, session: { ...session, status: 'completed' } });
    });
    expect(notes(root)).toBe(0);
    expect(input().props.value).toBe('and the docs');
    expect(send().props.disabled).toBe(false);
    act(() => send().props.onPress());
    expect(commandsSent().length).toBeGreaterThan(0);
  });

  it('does not keep the stored window as earlier entries of the live one', () => {
    const root = show(SessionScreen);
    expect(texts(root)).toContain('Stored answer');
    act(() => {
      useLiveStore.getState().applyDetail(HOST, PANE, {
        ...detail, revision: 3, entries: [{ ...detail.entries[0]!, id: 'new', text: 'Live answer', timestamp: '2026-12-25T02:59:00Z' }],
      });
    });
    expect(notes(root)).toBe(0);
    expect(texts(root)).toContain('Live answer');
    expect(texts(root)).not.toContain('Stored answer');
  });

  it('stops the time of a stored loop where it was received', () => {
    const words = (root: ReactTestInstance) => texts(root).split('\n').filter((line) => !line.includes('Stored data'));
    for (const Screen of [LoopsTab, LoopScreen] as ComponentType<never>[]) {
      jest.setSystemTime(RECEIVED);
      const then = words(show(Screen));
      act(() => renderer!.unmount());
      jest.setSystemTime(NOW);
      const root = show(Screen);
      expect(words(root)).toEqual(then);
      act(() => jest.advanceTimersByTime(30 * 60 * 1000));
      expect(words(root)).toEqual(then);
      act(() => renderer!.unmount());
    }
  });

  it('has the bot buttons off while the bots are stored', async () => {
    const approval = { id: 'a1', botId: 'b1', handle: 'kong', text: 'Run it?' } as never;
    for (const [Card, props] of [
      [PauseAllCard, { hostId: HOST, hostName: 'Mac', paused: true }],
      [ApprovalCard, { hostId: HOST, hostName: 'Mac', approval }],
    ] as [ComponentType<never>, Record<string, unknown>][]) {
      const root = show(Card, props);
      await pressEverything(root);
      await pressEverything(root);
      expect(commandsSent()).toEqual([]);
      act(() => {
        useBotsStore.getState().apply(HOST, bots, 1);
      });
      await pressEverything(root);
      await pressEverything(root);
      expect(commandsSent().length).toBeGreaterThan(0);
      act(() => renderer!.unmount());
      mockCalls = [];
      useBotsStore.setState({ hosts: {} });
    }
  });
});

describe('my tasks across paired computers (MC-559)', () => {
  const waiting = { ...session, pendingQuestions: 2, pendingPermissions: 1 };
  const complete = { ...session, status: 'completed' as const, id: 'done', title: 'Finished' };
  const page = { ...state, sessions: [waiting, complete] };
  const online = { current: true, loading: false, needsRepair: false };
  const question = (id: string): MobilePermission => ({
    id, runId: 'run', title: id, toolName: 'AskUserQuestion', summary: '', fields: [], canAllow: false,
    questionnaire: {
      questions: [{ header: id, question: id, multiSelect: false, options: [{ label: 'Yes', description: '' }] }],
    },
  });
  const summary = (windows: number, requests: number) => t('myWork.summary', { windows, requests });
  const breakdown = (count: number) => t('myWork.questions', { count }) + ' · ' + t('myWork.permissions', { count: 1 });

  it('opens alerts with both counts, then drops stale requests from the dashboard when the link fails', () => {
    useLiveStore.setState({ states: { [HOST]: page } });
    useDashboardStore.getState().setPoll(HOST, online);
    const root = show(DashboardTab);
    expect(texts(root)).toContain(summary(1, 3));
    expect(texts(root)).toContain(breakdown(2));
    expect(texts(root)).toContain(t('myWork.results', { count: 1 }));
    const shortcut = root.findAll((node) => node.props.accessibilityHint === t('phone.tabs.alerts') && node.props.onPress)[0]!;
    act(() => shortcut.props.onPress());
    expect(router.push).toHaveBeenCalledWith('/alerts');
    act(() => useDashboardStore.getState().setPoll(HOST, { ...online, error: 'No tunnel', current: false }));
    expect(texts(root)).toContain(t('myWork.checking'));
    expect(texts(root)).not.toContain(summary(1, 3));
    expect(texts(root)).not.toContain(t('phone.card.questions', { count: 2 }));
    expect(commandsSent()).toEqual([]);
  });

  it('opens the newest notification outside the panes already counted as requests', () => {
    const marked: MobileSessionSummary = {
      ...session, id: 'bell', attention: { kind: 'bell', text: '', at: '2026-12-25T01:58:00Z' },
    };
    const asking: MobileSessionSummary = {
      ...waiting, attention: { kind: 'question', text: 'Ready?', at: '2026-12-25T01:59:00Z' },
    };
    useLiveStore.setState({ states: { [HOST]: { ...page, sessions: [asking, marked] } } });
    useDashboardStore.getState().setPoll(HOST, online);
    const root = show(DashboardTab);
    expect(texts(root)).toContain(summary(1, 3));
    expect(texts(root)).toContain(t('attention.dashboard', { count: 1 }));
    const row = root.findAll((node) => node.props.onPress && node.props.accessibilityHint === t('attention.dashboardHelp'))[0]!;
    act(() => row.props.onPress());
    expect(router.push).toHaveBeenCalledWith('/host/mac/session/bell');
  });

  it('keeps same-ID panes on two computers distinct, independent of read marks and bot approvals', () => {
    const host = useHostsStore.getState().hosts[0]!;
    useHostsStore.setState({ hosts: [host, { ...host, id: 'pc', name: 'PC' }] });
    useLiveStore.setState({ states: {
      [HOST]: { ...page, sessions: [waiting, waiting, complete] },
      pc: { ...page, hostName: 'PC', sessions: [{ ...session, pendingPermissions: 1 }] },
    } });
    useDashboardStore.setState({ polls: { [HOST]: online, pc: online } });
    const approval = { id: 'a', rule: 'On issue', type: 'github', subject: 'Check it', what: 'run', at: '2026-12-25T02:59:00Z' };
    useBotsStore.getState().apply(HOST, { ...bots, approvals: [approval, approval] }, undefined);
    const root = show(AlertsTab);
    expect(texts(root)).toContain(summary(2, 4));
    expect(texts(root)).toContain(t('myWork.bots', { count: 1 }));
    expect(texts(root)).toContain(t('myWork.results', { count: 1 }));
    const row = root.findAll((node) => node.props.onPress && node.props.accessibilityLabel?.includes(', PC'))[0]!;
    act(() => row.props.onPress());
    expect(router.push).toHaveBeenCalledWith('/host/pc/session/pane-1');
    const reveal = root.findAll((node) => node.props.onPress && node.props.accessibilityState?.expanded === false)[0]!;
    act(() => reveal.props.onPress());
    expect(root.findAllByType(ApprovalCard)).toHaveLength(1);
    const skip = root.findAllByType(Button).find(({ props }) => props.label === t('automation.approvals.skip'))!.props.onPress;
    act(() => useHostsStore.setState({ status: { pc: { reachability: 'offline' } } }));
    expect(texts(root)).toContain(summary(1, 3));
    expect(texts(root)).toContain(t('myWork.checking'));
    // The user read the window, then answered just one question on another device.
    act(() => useLiveStore.getState().applyState(HOST, {
      ...page, revision: 51, botsRevision: 7, sessions: [{ ...waiting, pendingQuestions: 1 }, complete],
    }));
    expect(texts(root)).toContain(summary(1, 2));
    expect(texts(root)).toContain(breakdown(1));
    expect(root.findAllByType(ApprovalCard)).toHaveLength(0);
    act(() => skip());
    expect(commandsSent()).toEqual([]);
  });

  it.each([8, 1])('rechecks bot approvals after reconnect from revision %i to 1, ignoring an older read', async (before) => {
    const old = { id: 'a', rule: 'On issue', type: 'github', subject: 'Old request', what: 'run', at: '2026-12-25T02:59:00Z' };
    const prior = { ...bots, approvals: [old] };
    const fresh = { ...bots, approvals: [{ ...old, subject: 'New request' }] };
    useLiveStore.getState().applyState(HOST, { ...page, botsRevision: before });
    useBotsStore.getState().apply(HOST, prior, before);
    useDashboardStore.getState().setPoll(HOST, online);
    const Screens = () => createElement(Fragment, null, createElement(BotsPoller, { hostId: HOST }),
      createElement(BotsTab), createElement(AlertsTab));
    const root = show(Screens);
    const heading = t('myWork.bots', { count: 1 });
    expect(texts(root)).toContain(heading);
    const oldSkip = root.findAllByType(Button).find(({ props }) => props.label === t('automation.approvals.skip'))!.props.onPress;
    expect(mockBotReads).toHaveLength(1);
    act(() => useLiveStore.getState().applyState(HOST, { ...page, revision: 1, botsRevision: 1 }, true));
    expect(texts(root)).not.toContain(heading);
    expect(texts(root)).not.toContain(old.subject);
    expect(texts(root)).toContain('kong');
    expect(mockBotReads).toHaveLength(2);
    act(() => oldSkip());
    expect(commandsSent()).toEqual([]);
    await act(async () => { mockBotReads[1]!(fresh); });
    expect(texts(root)).toContain('New request');
    expect(texts(root)).toContain(heading);
    await act(async () => { mockBotReads[0]!(prior); });
    expect(texts(root)).toContain('New request');
    expect(texts(root)).not.toContain(old.subject);
    act(() => oldSkip());
    expect(commandsSent()).toEqual([]);
    act(() => useLiveStore.getState().applyState(HOST, { ...page, revision: 2, botsRevision: 1 }));
    expect(mockBotReads).toHaveLength(2);
  });

  it('does not drop a new same-ID approval when a decision on the previous connection finishes', async () => {
    const prior = { id: 'shared', rule: 'On issue', type: 'github', subject: 'Old request', what: 'run', at: '2026-12-25T02:59:00Z' };
    useLiveStore.getState().applyState(HOST, { ...page, botsRevision: 1 });
    useBotsStore.getState().apply(HOST, { ...bots, approvals: [prior] }, 1);
    useDashboardStore.getState().setPoll(HOST, online);
    const root = show(BotsTab);
    const skip = root.findAllByType(Button).find(({ props }) => props.label === t('automation.approvals.skip'))!;
    act(() => skip.props.onPress());
    expect(mockApprovalReplies).toHaveLength(1);
    act(() => useLiveStore.getState().applyState(HOST, { ...page, revision: 1, botsRevision: 1 }, true));
    act(() => useBotsStore.getState().apply(HOST, { ...bots, approvals: [{ ...prior, subject: 'New request' }] }, 1));
    await act(async () => { mockApprovalReplies[0]!({ note: 'Done' }); });
    expect(texts(root)).toContain('New request');
    expect(commandsSent()).toEqual(['botApproval']);
  });

  it('resets the input and rejects a stale approval on a reused route with the same IDs', () => {
    mockCurrent = true;
    const permission: MobilePermission = {
      id: 'approve', runId: 'run', title: 'Review', toolName: 'Read', summary: '', fields: [], canAllow: true,
    };
    const data = { ...detail, session: { ...session, status: 'idle' as const, pendingPermissions: 1 }, permissions: [permission] };
    useLiveStore.getState().applyDetail(HOST, PANE, data);
    useLiveStore.getState().applyDetail('pc', PANE, data);
    const root = show(SessionScreen);
    const input = () => root.findAll((node) => node.props.testID === 'composer-input' && typeof node.type !== 'string')[0]!;
    const allow = () => root.findAllByType(Button).find(({ props }) => props.label === t('permission.allow'))!.props.onPress;
    act(() => input().props.onChangeText('Only on Mac'));
    const oldSend = root.findAll((node) => node.props.accessibilityLabel === t('phone.composer.send') && node.props.onPress)[0]!.props.onPress;
    const oldAllow = allow();
    mockParams = { hostId: 'pc', sessionId: PANE };
    act(() => renderer!.update(createElement(SessionScreen)));
    expect(input().props.value).toBe('');
    act(() => oldSend());
    act(() => oldAllow());
    expect(commandsSent()).toEqual([]);
    act(() => allow()());
    expect(commandsSent()).toEqual(['respondPermission']);
  });

  it('starts with the first question when only the window changes on a reused route', () => {
    mockCurrent = true;
    const permissions = [question('first'), question('second')];
    useLiveStore.getState().applyDetail(HOST, PANE, { ...detail, session: waiting, permissions });
    useLiveStore.getState().applyDetail(HOST, 'other', { ...detail, session: { ...waiting, id: 'other' }, permissions });
    const root = show(SessionScreen);
    const next = root.findAllByType(Button).find(({ props }) => props.label === t('graph.block.nextRequest'))!;
    act(() => next.props.onPress());
    expect(root.findByType(QuestionnaireCard).props.permission.id).toBe('second');
    mockParams = { hostId: HOST, sessionId: 'other' };
    act(() => renderer!.update(createElement(SessionScreen)));
    expect(root.findByType(QuestionnaireCard).props.permission.id).toBe('first');
  });

  it('keeps drafts separate for identical questions in the same pane on two computers', () => {
    const request = question('draft');
    const mount = (hostId: string) => {
      const root = show(QuestionnaireCard as ComponentType<never>, {
        hostId, sessionId: PANE, permission: request, questionnaire: request.questionnaire, busy: false, waiting: 1,
        maxBodyHeight: 240, onCancel: jest.fn(), onAnswer: jest.fn(),
      });
      return () => root.findAll((node) => node.props.accessibilityLabel === 'Yes' && node.props.onPress)[0]!;
    };
    const mac = mount(HOST);
    act(() => mac().props.onPress());
    expect(mac().props.accessibilityState.checked).toBe(true);
    act(() => renderer!.unmount());
    const pc = mount('pc');
    expect(pc().props.accessibilityState.checked).toBe(false);
    act(() => renderer!.unmount());
    expect(mount(HOST)().props.accessibilityState.checked).toBe(true);
  });

  it('lets the user choose which pending question to answer and sends only a single answer', () => {
    mockCurrent = true;
    const first = question('q1');
    const second = question('q2');
    useLiveStore.getState().applyDetail(HOST, PANE, { ...detail, session: waiting, permissions: [first, second] });
    const root = show(SessionScreen);
    const expired = root.findByType(QuestionnaireCard).props.onAnswer;
    const next = root.findAllByType(Button).find(({ props }) => props.label === t('graph.block.nextRequest'))!;
    act(() => next.props.onPress());
    const active = root.findByType(QuestionnaireCard).props;
    expect(active.permission.id).toBe('q2');
    act(() => expired({ q1: { selectedOptions: ['Yes'] } }));
    expect(commandsSent()).toEqual([]);
    act(() => {
      active.onAnswer({ q2: { selectedOptions: ['Yes'] } });
      active.onAnswer({ q2: { selectedOptions: ['Yes'] } });
    });
    expect(commandsSent()).toEqual(['answer']);
  });

  it('rejects an expired terminal prompt and a tap after the connection drops', () => {
    mockCurrent = true;
    const prompt = { id: 'term-1', handle: 'h', text: 'Continue?', kind: 'yesNo' as const, options: [] };
    useLiveStore.getState().applyDetail(HOST, PANE, { ...detail, terminalPrompt: prompt });
    const root = show(SessionScreen);
    const first = root.findByType(TerminalPromptCard).props.onAnswer;
    const second = { ...detail, revision: 91, terminalPrompt: { ...prompt, id: 'term-2' } };
    act(() => useLiveStore.getState().applyDetail(HOST, PANE, second));
    act(() => first('yes'));
    const current = root.findByType(TerminalPromptCard).props.onAnswer;
    mockCurrent = false;
    act(() => useLiveStore.getState().applyDetail(HOST, PANE, { ...second, revision: 92 }));
    act(() => current('yes'));
    expect(commandsSent()).toEqual([]);
  });

  it('does not send from an expired question or replace it with the next actionable card', () => {
    mockCurrent = true;
    const first = question('first');
    const second = question('second');
    useLiveStore.getState().applyDetail(HOST, PANE, { ...detail, session: waiting, permissions: [first, second] });
    const root = show(SessionScreen);
    const before = root.findByType(QuestionnaireCard).props;
    expect(before.permission.id).toBe('first');
    act(() => useLiveStore.getState().applyDetail(HOST, PANE, { ...detail, revision: 91, permissions: [second] }));
    expect(root.findAllByType(QuestionnaireCard)).toHaveLength(0);
    act(() => before.onAnswer({ first: { selectedOptions: ['Yes'] } }));
    expect(commandsSent()).toEqual([]);
    const next = root.findAllByType(Button).find((node) => node.props.label === t('graph.block.nextRequest'))!;
    act(() => next.props.onPress());
    const remaining = root.findByType(QuestionnaireCard).props;
    expect(remaining.permission.id).toBe('second');
    mockCurrent = false;
    act(() => useLiveStore.getState().applyDetail(HOST, PANE, { ...detail, revision: 92, permissions: [second] }));
    act(() => remaining.onAnswer({ second: { selectedOptions: ['Yes'] } }));
    expect(commandsSent()).toEqual([]);
  });
});
