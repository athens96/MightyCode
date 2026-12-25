import { createElement, type ComponentType, type ReactNode } from 'react';
import { Text } from 'react-native';
import TestRenderer, { act, type ReactTestInstance, type ReactTestRenderer } from 'react-test-renderer';
import type { MobileBots, MobileLoops, MobileSessionDetail, MobileSessionSummary, MobileState } from '@/api/types';
import { parseBots } from '@/lib/bots';
import { resetLanguage, t } from '@/lib/i18n';
import { parseLoops } from '@/lib/loops';

/**
 * MC-545: the screens before the computer has answered. The client is there and the live capabilities are known in these tests, as
 * in the moment between a tunnel opening and its first answers: only that the data is the stored one keeps a command from going.
 */

let mockParams: Record<string, string> = {};
/** Every call a screen made on the client, by name. */
let mockCalls: string[] = [];
const mockClient = new Proxy({} as Record<string, unknown>, {
  get: (_, name) => (...args: unknown[]) => {
    mockCalls.push(String(name));
    if (name === 'onNotify' || name === 'onStateChange') return () => undefined;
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
    'mighty', 'files', 'pane', 'history', 'queue', 'queueEdit', 'settings', 'commands', 'savedPrompts', 'attachments', 'submit-mode', 'loops', 'loopControl',
  ],
  useRunsAntigravity: () => true,
}));
jest.mock('@/hooks/use-long-poll', () => ({
  useLongPoll: () => ({ loading: true, error: undefined, needsRepair: false, refresh: jest.fn() }),
}));
jest.mock('@/lib/push/runtime', () => ({ pushViewing: { enter: jest.fn(), leave: jest.fn() } }));
jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/store/live', () => ({ ...jest.requireActual('@/store/live'), useHostClient: () => mockClient }));

import { ApprovalCard, PauseAllCard } from '@/components/bots';
import { NewSessionSheet } from '@/components/new-session-sheet';
import { SessionRow } from '@/components/session-card';
import { useBotsStore } from '@/store/bots';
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
function pressEverything(root: ReactTestInstance): void {
  // Taken before the first press: one press can take the others' controls off the screen.
  const presses = root
    .findAll((item) => typeof item.props.onPress === 'function' && typeof item.type !== 'string')
    .map((node) => node.props.onPress as () => void);
  for (const press of presses) act(() => press());
}

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());
beforeEach(() => {
  jest.useFakeTimers({ now: NOW });
  mockCalls = [];
  mockParams = { hostId: HOST, sessionId: PANE, botId: 'b1', loopId: 'l1' };
  const paired = {
    id: HOST, name: 'Mac', serverId: 's', relayUrl: 'wss://relay.test', hostPublicKeyB64: 'k', hostId: 'h', appVersion: '0.8.12',
    pairedAt: '2026-12-01T00:00:00Z',
  };
  useHostsStore.setState({ hosts: [paired], keys: {}, tokens: { [HOST]: 'token' }, loaded: true });
  useLiveStore.setState({ states: {}, details: {}, detailReceivedAt: {}, capabilities: {}, hostIdentity: {}, commands: {} });
  useBotsStore.setState({ hosts: {} });
  useLoopsStore.setState({ hosts: {} });
  const kept = <T,>(data: T) => ({ [HOST]: { data, receivedAt: RECEIVED } });
  useStoredStore.setState({ info: {}, state: kept(state), bots: kept(bots), loops: kept(loops), details: {} });
  useStoredStore.getState().putDetail(HOST, PANE, { data: detail, receivedAt: RECEIVED });
});
afterEach(() => {
  act(() => renderer?.unmount());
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
  ])('shows %s with one note of when it was received, and sends no command from it', (_, Screen, content) => {
    const root = show(Screen);
    expect(texts(root)).toContain(content);
    expect(notes(root)).toBe(1);
    expect(texts(root)).toContain('Stored data');
    pressEverything(root);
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

  it('has the bot buttons off while the bots are stored', () => {
    const approval = { id: 'a1', botId: 'b1', handle: 'kong', text: 'Run it?' } as never;
    for (const [Card, props] of [
      [PauseAllCard, { hostId: HOST, hostName: 'Mac', paused: true }],
      [ApprovalCard, { hostId: HOST, hostName: 'Mac', approval }],
    ] as [ComponentType<never>, Record<string, unknown>][]) {
      const root = show(Card, props);
      pressEverything(root);
      pressEverything(root);
      expect(commandsSent()).toEqual([]);
      act(() => {
        useBotsStore.getState().apply(HOST, bots, 1);
      });
      pressEverything(root);
      pressEverything(root);
      expect(commandsSent().length).toBeGreaterThan(0);
      act(() => renderer!.unmount());
      mockCalls = [];
      useBotsStore.setState({ hosts: {} });
    }
  });
});
