import { createElement } from 'react';
import { Text, TextInput } from 'react-native';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { router } from 'expo-router';
import type { MobileState } from '@/api/types';
import type { LongPollOptions } from '@/hooks/use-long-poll';
import { GlanceRoot } from '@/components/glance-root';
import { PermissionCard } from '@/components/permission-card';
import { glanceSettings } from '@/lib/glance/settings';
import { hostTasks, taskKey } from '@/lib/glance/model';
import type { WidgetSnapshot } from '@/lib/glance/widget';
import { resetLanguage, t } from '@/lib/i18n';
import { disconnectGlance } from '@/store/glance';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import GlanceScreen from '../../app/glance';
import { host, now, pane, paired, salt, state, usage } from './glance-fixtures';

let mockParams: { view?: string; task?: string; answer?: string } = {};
let mockPoll: LongPollOptions<MobileState>;
const mockWidget = jest.fn(async (_payload: string | null) => true);
const mockClient = {
  state: jest.fn(), glance: jest.fn(), session: jest.fn(), submit: jest.fn(), respondPermission: jest.fn(), answer: jest.fn(),
  stop: jest.fn(),
};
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
jest.mock('expo-haptics', () => ({ selectionAsync: async () => undefined, impactAsync: async () => undefined, ImpactFeedbackStyle: {} }));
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
jest.mock('@/components/permission-card', () => ({ PermissionCard: () => null }));
jest.mock('@/components/questionnaire-card', () => ({ QuestionnaireCard: () => null }));

const { id } = paired();
const key = taskKey(salt, hostTasks(host())[0]!);
let screen: ReactTestRenderer;
let root: ReactTestRenderer | undefined;

function text() {
  return screen.root.findAllByType(Text).map((node) => [node.props.children].flat(3).join(''));
}

function shows(value: string) {
  return text().some((line) => line.includes(value));
}

/** The last button (the sheet sits after the page) whose label is `label`. */
async function press(label: string) {
  const node = screen.root.findAllByType(Text).filter((each) => [each.props.children].flat().join('') === label).at(-1)!;
  let target = node.parent;
  while (target && !target.props.onPress) target = target.parent;
  await act(async () => { target!.props.onPress(); });
}

function detail(permissions: unknown[] = []) {
  return { protocol: 1, revision: 10, session: pane('pane-approval', { title: 'Tests' }), entries: [], permissions };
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
  mockClient.session.mockResolvedValue(detail());
  mockClient.submit.mockResolvedValue({ accepted: true });
  mockClient.respondPermission.mockResolvedValue({ ok: true });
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

describe('the 지금 screen and its widget links (MC-475)', () => {
  it('lands on the limits, shows what is left of each and turns unknown on disconnect', async () => {
    await mount({ view: 'limits' });
    await sync();
    expect(shows(t('glanceMobile.limitsTitle'))).toBe(true);
    expect(text()).toContain('28%');
    expect(text()).toContain('14%');
    expect(mockClient.glance).toHaveBeenCalledTimes(1);
    await act(async () => { disconnectGlance(id); });
    expect(shows(t('glanceMobile.offline'))).toBe(true);
    expect(text()).not.toContain('28%');
    expect(router.push).not.toHaveBeenCalled();
  });

  it('opens a widget task in a sheet once the computers answer, and the chat only after checking it again', async () => {
    await mount({ task: key });
    expect(shows(t('glanceMobile.verifying'))).toBe(true);
    expect(mockClient.state).not.toHaveBeenCalled();
    await sync();
    expect(mockParams.task).toBeUndefined();
    expect(mockClient.session).toHaveBeenCalledWith('pane-approval', expect.objectContaining({ wait: 0 }));
    expect(screen.root.findAllByType(TextInput)).toHaveLength(1);
    expect(router.push).not.toHaveBeenCalled();
    await press(t('glanceMobile.openTask'));
    expect(mockClient.state).toHaveBeenCalledTimes(1);
    expect(router.push).toHaveBeenCalledWith('/host/computer-local/session/pane-approval');
  });

  it('answer=1 opens the sheet ready to reply and sends the reply to the waiting pane', async () => {
    await mount({ task: key, answer: '1' });
    await sync();
    const input = screen.root.findByType(TextInput);
    expect(input.props.autoFocus).toBe(true);
    await act(async () => { input.props.onChangeText(' yes, go ahead '); });
    await act(async () => {
      screen.root.findAll((node) => node.props.accessibilityLabel === t('glanceMobile.send') && !!node.props.onPress)[0]!.props.onPress();
    });
    expect(mockClient.submit).toHaveBeenCalledWith('pane-approval', 'yes, go ahead', {});
    expect(screen.root.findAllByType(TextInput)).toHaveLength(0);
  });

  it('answers a plain approval in place', async () => {
    const permission = { id: 'req-1', runId: 'run-1', toolName: 'Bash', title: 'Run', fields: [], summary: 'ls', canAllow: true };
    mockClient.session.mockResolvedValue(detail([permission]));
    await mount({ task: key });
    await sync();
    const card = screen.root.findByType(PermissionCard);
    await act(async () => { card.props.onDecide(true); });
    expect(mockClient.respondPermission).toHaveBeenCalledWith('pane-approval', { requestId: 'req-1', runId: 'run-1', allow: true });
  });

  it('shows the list and no action for a task that ended between painting the widget and verifying its link', async () => {
    mockClient.state.mockResolvedValue({ ...state(), sessions: [] });
    await mount({ task: key });
    await act(async () => { mockPoll.onData({ ...state(), sessions: [] }, true); });
    expect(router.push).not.toHaveBeenCalled();
    expect(shows(t('glanceMobile.missing'))).toBe(true);
    expect(mockClient.session).not.toHaveBeenCalled();
  });

  it('starts a new request on the only computer that answers', async () => {
    await mount({ view: 'new' });
    await sync();
    expect(router.push).toHaveBeenCalledWith('/host/computer-local');
  });

  it('explains how to turn on limits when the computer keeps them private', async () => {
    mockClient.glance.mockResolvedValue({ ...usage(), quotaState: 'private', quotas: [] });
    await mount();
    await sync();
    expect(shows(t('glanceMobile.limitsOff'))).toBe(true);
    expect(shows(t('glanceMobile.limitsStep1'))).toBe(false);
    await press(t('glanceMobile.limitsHow'));
    expect(shows(t('glanceMobile.limitsStep1'))).toBe(true);
  });

  it('opens the steps straight from the widget', async () => {
    await mount({ view: 'limits-help' });
    expect(shows(t('glanceMobile.limitsStep3'))).toBe(true);
  });

  it('removes names and limits when the pairing is revoked', async () => {
    await mount({ view: 'limits' });
    await sync();
    expect(shows('Studio')).toBe(true);
    await act(async () => { useHostsStore.setState({ tokens: {} }); });
    expect(shows('Studio')).toBe(false);
    expect(text()).not.toContain('28%');
    expect(shows(t('phone.hosts.reachability.unauthorized'))).toBe(true);
  });

  it('offers pairing after all computers have been removed without following a link', async () => {
    useHostsStore.setState({ hosts: [] });
    await mount({ task: key });
    expect(shows(t('glanceMobile.noHosts'))).toBe(true);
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
