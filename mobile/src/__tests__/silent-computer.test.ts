import { createElement } from 'react';
import { RefreshControl } from 'react-native';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { parseBots } from '@/lib/bots';
import { resetLanguage } from '@/lib/i18n';

/** What a computer that does not answer does to a request: relay/transport.ts gives it up after this long. */
const TIMEOUT_MS = 45_000;
type Ask = { answer: (value: unknown) => void; signal: AbortSignal };
const mockBots: Ask[] = [];
const mockLoops: Ask[] = [];
const mockAsk = (list: Ask[]) => (signal: AbortSignal) => new Promise((resolve, reject) => {
  list.push({ answer: resolve, signal });
  setTimeout(() => reject(new Error('No answer from the computer.')), TIMEOUT_MS);
});
const mockMac = { bots: mockAsk(mockBots), loops: mockAsk(mockLoops) };
const mockOther = { bots: mockAsk(mockBots), loops: mockAsk(mockLoops) };
let mockClient: typeof mockMac;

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
jest.mock('react-native-safe-area-context', () => ({ useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }) }));
jest.mock('@/hooks/use-capabilities', () => ({ useCapabilities: () => ['bots', 'loops'] }));
jest.mock('@/hooks/use-long-poll', () => ({
  useLongPoll: () => ({ current: true, loading: false, error: undefined, needsRepair: false, refresh: jest.fn() }),
}));
jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/store/live', () => ({ ...jest.requireActual('@/store/live'), useHostClient: () => mockClient }));

import { BotsPoller } from '@/components/bots-poller';
import { LoopsPoller } from '@/components/loops-poller';
import { ErrorBanner } from '@/components/ui';
import { refreshBots, useBotsStore } from '@/store/bots';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { refreshLoops, useLoopsStore } from '@/store/loops';
import BotScreen from '../../app/host/[hostId]/bot/[botId]';

const raw = { protocol: 1, bots: [{ id: 'b1', handle: 'kong', name: 'Kong', state: 'idle', home: { recent: [], metrics: [] } }], reports: [], approvals: [] };
const rawLoops = { protocol: 1, enabled: true, loops: [] };
const revise = (revision: number) => useLiveStore.setState({
  states: { mac: { protocol: 1, revision, botsRevision: revision, loopsRevision: revision, hostName: 'Mac', workspaces: [], sessions: [] } }, capabilities: { mac: ['bots', 'loops'] },
});

let renderer: ReactTestRenderer | undefined;
const draw = (element: ReturnType<typeof createElement>) => act(async () => {
  if (renderer) renderer.update(element);
  else renderer = TestRenderer.create(element);
});
const pass = (ms: number) => act(async () => { await jest.advanceTimersByTimeAsync(ms); });

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());
beforeEach(() => {
  jest.useFakeTimers();
  mockBots.length = 0;
  mockLoops.length = 0;
  mockClient = mockMac;
  useHostsStore.setState({
    hosts: [{
      id: 'mac', name: 'Mac', serverId: 's', relayUrl: 'wss://relay.test', hostPublicKeyB64: 'k', hostId: 'h', appVersion: '1.0.0', pairedAt: '2026-12-01T00:00:00Z',
    }],
    loaded: true,
  });
  revise(1);
  useBotsStore.setState({ hosts: {} });
  useLoopsStore.setState({ hosts: {} });
});
afterEach(async () => {
  await act(async () => renderer?.unmount());
  renderer = undefined;
  jest.useRealTimers();
});

it('ends the pull on a bot and says the error once the computer has not answered in time (MC-608)', async () => {
  useBotsStore.getState().apply('mac', parseBots(raw), undefined, Date.now());
  await draw(createElement(BotScreen));
  const spins = () => renderer!.root.findByType(RefreshControl).props.refreshing as boolean;
  await pass(5_000);
  await act(async () => renderer!.root.findByType(RefreshControl).props.onRefresh());
  expect(spins()).toBe(true);
  await pass(TIMEOUT_MS - 6_000);
  expect(spins()).toBe(true);
  await pass(1_000);
  expect(spins()).toBe(false);
  const { error } = useBotsStore.getState().hosts.mac!;
  expect(error).toBeTruthy();
  expect(renderer!.root.findByType(ErrorBanner).props.message).toBe(error);
  // The read that follows is the screen's own: no spinner.
  await pass(1_000);
  expect(useBotsStore.getState().hosts.mac!.loading).toBe(true);
  expect(spins()).toBe(false);
});

describe.each([
  { name: 'bots', Poller: BotsPoller, asks: mockBots, answer: raw, refresh: refreshBots, held: () => useBotsStore.getState().hosts.mac },
  { name: 'loops', Poller: LoopsPoller, asks: mockLoops, answer: rawLoops, refresh: refreshLoops, held: () => useLoopsStore.getState().hosts.mac },
])('the $name read', ({ Poller, asks, answer, refresh, held }) => {
  const poller = () => createElement(Poller, { hostId: 'mac', everyMs: 10_000 });

  it('is left to end by the timer, which reads again after it', async () => {
    await draw(poller());
    await pass(40_000);
    expect(asks).toHaveLength(1);
    expect(asks[0]!.signal.aborted).toBe(false);
    expect(held()!.loading).toBe(true);
    await pass(5_000);
    expect(held()).toMatchObject({ loading: false });
    expect(held()!.error).toBeTruthy();
    await pass(10_000);
    expect(asks).toHaveLength(2);
    await act(async () => asks[1]!.answer(answer));
    expect(held()!.loading).toBe(false);
    expect(held()!.error).toBeUndefined();
  });

  it('is followed by one more when something was asked or moved meanwhile', async () => {
    await draw(poller());
    await act(async () => { refresh('mac'); refresh('mac'); });
    await act(async () => revise(2));
    expect(asks).toHaveLength(1);
    await act(async () => asks[0]!.answer(answer));
    await pass(1_000);
    expect(asks).toHaveLength(2);
    await act(async () => asks[1]!.answer(answer));
    await pass(1_000);
    expect(asks).toHaveLength(2);
    expect(held()).toMatchObject({ revision: 2, loading: false });
  });

  it('is cut off when the computer changes and when the screen goes', async () => {
    await draw(poller());
    mockClient = mockOther;
    await draw(poller());
    expect(asks.map(({ signal }) => signal.aborted)).toEqual([true, false]);
    await act(async () => refresh('mac'));
    await act(async () => renderer!.unmount());
    renderer = undefined;
    expect(asks[1]!.signal.aborted).toBe(true);
    expect(held()!.loading).toBe(false);
    await pass(60_000);
    expect(asks).toHaveLength(2);
  });
});
