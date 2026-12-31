import { createElement, type ComponentType } from 'react';
import { RefreshControl } from 'react-native';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { parseBots } from '@/lib/bots';
import { resetLanguage } from '@/lib/i18n';

const mockReads: ((value: unknown) => void)[] = [];
const mockClient = { bots: jest.fn(() => new Promise((resolve) => mockReads.push(resolve))) };

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));
jest.mock('expo-router', () => ({
  Stack: Object.assign(() => null, { Screen: () => null }),
  router: { push: jest.fn(), back: jest.fn(), replace: jest.fn() },
  useLocalSearchParams: () => ({ hostId: 'mac', botId: 'b1' }),
  useFocusEffect: () => undefined,
}));
jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));
jest.mock('@/hooks/use-capabilities', () => ({ useCapabilities: () => ['bots'] }));
jest.mock('@/hooks/use-long-poll', () => ({
  useLongPoll: () => ({ current: true, loading: false, error: undefined, needsRepair: false, refresh: jest.fn() }),
}));
jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/store/live', () => ({ ...jest.requireActual('@/store/live'), useHostClient: () => mockClient }));

import { BotsPoller } from '@/components/bots-poller';
import { useBotsStore } from '@/store/bots';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import BotsTab from '../../app/(tabs)/bots';
import BotScreen from '../../app/host/[hostId]/bot/[botId]';

const raw = { protocol: 1, bots: [{ id: 'b1', handle: 'kong', name: 'Kong', state: 'idle', home: { recent: [], metrics: [] } }], reports: [], approvals: [] };
/** The tab's reads are the tab bar's poller's. */
const TabWithPoller = () => createElement('view' as never, null, createElement(BotsPoller, { hostId: 'mac', everyMs: 10_000 }), createElement(BotsTab));

let renderer: ReactTestRenderer | undefined;
beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());
beforeEach(() => {
  jest.useFakeTimers();
  mockReads.length = 0;
  useHostsStore.setState({
    hosts: [{
      id: 'mac', name: 'Mac', serverId: 's', relayUrl: 'wss://relay.test', hostPublicKeyB64: 'k', hostId: 'h', appVersion: '1.0.0', pairedAt: '2026-12-01T00:00:00Z',
    }],
    loaded: true,
  });
  useLiveStore.setState({
    states: { mac: { protocol: 1, revision: 1, hostName: 'Mac', workspaces: [], sessions: [] } }, capabilities: { mac: ['bots'] },
  });
  useBotsStore.setState({ hosts: {} });
  useBotsStore.getState().apply('mac', parseBots(raw), undefined, Date.now());
});
afterEach(async () => {
  await act(async () => renderer?.unmount());
  renderer = undefined;
  jest.useRealTimers();
});

it.each<[string, ComponentType]>([['the bots tab', TabWithPoller], ['a bot', BotScreen]])(
  'spins on %s for a pull, never for a read of its own (MC-601)', async (_, Screen) => {
    const spins = () => renderer!.root.findByType(RefreshControl).props.refreshing as boolean;
    const answer = () => act(async () => mockReads.at(-1)!(raw));
    await act(async () => { renderer = TestRenderer.create(createElement(Screen)); });
    await answer();
    const before = mockReads.length;
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(mockReads.length).toBe(before + 1);
    expect(useBotsStore.getState().hosts.mac!.loading).toBe(true);
    expect(spins()).toBe(false);
    await answer();
    await act(async () => renderer!.root.findByType(RefreshControl).props.onRefresh());
    expect(spins()).toBe(true);
    await answer();
    expect(spins()).toBe(false);
  });
