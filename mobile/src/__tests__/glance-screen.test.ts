import { createElement } from 'react';
import { Text } from 'react-native';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { router } from 'expo-router';
import type { MobileState } from '@/api/types';
import type { LongPollOptions } from '@/hooks/use-long-poll';
import { GlanceRoot } from '@/components/glance-root';
import { glanceSettings } from '@/lib/glance/settings';
import { hostTasks, taskKey } from '@/lib/glance/model';
import type { WidgetSnapshot } from '@/lib/glance/widget';
import { resetLanguage, t } from '@/lib/i18n';
import { disconnectGlance } from '@/store/glance';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import GlanceScreen from '../../app/glance';
import { host, now, paired, salt, state, usage } from './glance-fixtures';

let mockParams: { view?: string; task?: string } = {};
let mockPoll: LongPollOptions<MobileState>;
const mockWidget = jest.fn(async (_payload: string | null) => true);
const mockClient = { state: jest.fn(), glance: jest.fn() };
const mockRefresh = jest.fn();
jest.mock('expo', () => ({
  requireOptionalNativeModule: (name: string) => name === 'MightyLiveProgress'
    ? { setHomeWidget: (json: string | null) => mockWidget(json) } : null,
}));
jest.mock('expo-secure-store', () => ({
  getItemAsync: async () => null, setItemAsync: async () => undefined, deleteItemAsync: async () => undefined,
}));
jest.mock('expo-router', () => ({
  Stack: { Screen: () => null },
  router: {
    canGoBack: () => false,
    setParams: (params: typeof mockParams) => { mockParams = { ...mockParams, ...params }; },
    push: jest.fn(),
  },
  useLocalSearchParams: () => mockParams,
  useFocusEffect: (effect: () => void) => jest.requireActual('react').useEffect(effect, [effect]),
}));
jest.mock('react-native-safe-area-context', () => ({ useSafeAreaInsets: () => ({ bottom: 0 }) }));
jest.mock('@/hooks/use-long-poll', () => ({
  useLongPoll: (poll: LongPollOptions<MobileState>) => {
    mockPoll = poll;
    return { loading: false, needsRepair: false, refresh: mockRefresh };
  },
}));
jest.mock('@/store/live', () => ({ ...jest.requireActual('@/store/live'), useHostClient: () => mockClient }));
jest.mock('@/lib/push/host-lease', () => ({
  withHostClient: (_id: string, read: (client: typeof mockClient, signal: AbortSignal) => Promise<boolean>) =>
    read(mockClient, new AbortController().signal),
}));
jest.mock('@/components/bots-poller', () => ({ BotsPoller: () => null }));
jest.mock('@/components/loops-poller', () => ({ LoopsPoller: () => null }));
jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/components/provider-mark', () => ({ ProviderMark: () => null }));

const { id } = paired();
const key = taskKey(salt, hostTasks(host())[0]!);
let screen: ReactTestRenderer;
let root: ReactTestRenderer | undefined;

function text() {
  return screen.root.findAllByType(Text).map((node) => node.props.children);
}

async function mount(params: typeof mockParams = {}) {
  mockParams = params;
  await act(async () => { screen = TestRenderer.create(createElement(GlanceScreen)); });
}

async function sync() {
  await act(async () => { mockPoll.onData(state(), true); });
}

beforeEach(() => {
  jest.spyOn(Date, 'now').mockReturnValue(now);
  resetLanguage('ko');
  mockClient.state.mockResolvedValue(state());
  mockClient.glance.mockResolvedValue(usage());
  useHostsStore.setState({ loaded: true, hosts: [paired()], tokens: { [id]: 'test' }, keys: {}, status: {}, clientId: salt });
  useLiveStore.setState({ states: {}, capabilities: { [id]: ['glance'] } });
});

afterEach(async () => {
  await act(async () => {
    screen?.unmount();
    root?.unmount();
  });
  root = undefined;
  await glanceSettings.setShowNames(false);
  disconnectGlance(id, true);
  jest.restoreAllMocks();
  jest.clearAllMocks();
});

describe('opening a home widget link (MC-418)', () => {
  it('opens usage, displays every model and both quota windows and switches to unknown on disconnect', async () => {
    await mount({ view: 'usage' });
    await sync();
    expect(text()).toContain(t('glanceMobile.byModel'));
    expect(text()).toContain(t('glanceMobile.used', { count: 72 }));
    expect(text()).toContain(t('glanceMobile.used', { count: 86 }));
    expect(text()).not.toContain('private prompt');
    expect(mockClient.glance).toHaveBeenCalledTimes(1);
    await act(async () => { disconnectGlance(id); });
    expect(text()).toContain(t('glanceMobile.offline'));
    expect(text()).not.toContain(t('glanceMobile.byModel'));
    expect(router.push).not.toHaveBeenCalled();
  });

  it('waits for the first state, revalidates the task and opens the source once', async () => {
    await mount({ task: key });
    expect(text()).toContain(t('glanceMobile.verifying'));
    expect(mockClient.state).not.toHaveBeenCalled();
    await sync();
    expect(mockClient.state).toHaveBeenCalledTimes(1);
    expect(router.push).toHaveBeenCalledWith('/host/computer-local/session/pane-approval');
    expect(mockParams.task).toBeUndefined();
    await sync();
    expect(router.push).toHaveBeenCalledTimes(1);
  });

  it('shows the list and no action for a task that ended between painting the widget and verifying its link', async () => {
    mockClient.state.mockResolvedValue({ ...state(), sessions: [] });
    await mount({ task: key });
    await sync();
    expect(router.push).not.toHaveBeenCalled();
    expect(text()).toContain(t('glanceMobile.missing'));
    expect(mockRefresh).toHaveBeenCalledTimes(1);
  });

  it('returns to the list immediately once all hosts confirm a stale key is missing', async () => {
    await mount({ task: key });
    await act(async () => { mockPoll.onData({ ...state(), sessions: [] }, true); });
    expect(text()).toContain(t('glanceMobile.missing'));
    expect(mockClient.state).not.toHaveBeenCalled();
    expect(router.push).not.toHaveBeenCalled();
  });

  it('removes names and usage when the pairing is revoked while looking at usage', async () => {
    await mount({ view: 'usage' });
    await sync();
    expect(text()).toContain('Studio');
    await act(async () => { useHostsStore.setState({ tokens: {} }); });
    expect(text()).not.toContain('Studio');
    expect(text()).not.toContain(t('glanceMobile.byModel'));
    expect(text()).toContain(t('phone.hosts.repairDetail'));
  });

  it('offers pairing after all computers have been removed without following a link', async () => {
    useHostsStore.setState({ hosts: [] });
    await mount({ task: key });
    expect(text()).toContain(t('glanceMobile.noHosts'));
    expect(router.push).not.toHaveBeenCalled();
    expect(mockClient.state).not.toHaveBeenCalled();
  });

  it('publishes only permitted titles, hides them immediately when turned off and clears the last pairing', async () => {
    await mount();
    await act(async () => { root = TestRenderer.create(createElement(GlanceRoot)); });
    await sync();
    const last = () => JSON.parse(mockWidget.mock.calls.at(-1)![0]!) as WidgetSnapshot;
    expect(last()).toMatchObject({ active: 3, needsAttention: 1, tokens: 100_000 });
    expect(last().tasks.every((task) => !task.host && !task.title)).toBe(true);
    await act(async () => { await glanceSettings.setShowNames(true); });
    expect(last().tasks[0]).toMatchObject({ key, title: 'Tests', host: 'Studio', waiting: true });
    // MC-458: after opting in, an automatically titled pane reads as its request.
    expect(JSON.stringify(last())).toContain('private prompt');
    await act(async () => { await glanceSettings.setShowNames(false); });
    expect(last().tasks.every((task) => !task.host && !task.title)).toBe(true);
    expect(JSON.stringify(last())).not.toContain('private prompt');
    await act(async () => { useHostsStore.setState({ hosts: [] }); });
    expect(mockWidget).toHaveBeenLastCalledWith(null);
  });
});
