import { createElement, type ReactElement } from 'react';
import { StyleSheet } from 'react-native';
import TestRenderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { ApiError, createClient, type MobileClient, type RelayChannel } from '@/api/client';
import type { MobileWebApprovals } from '@/api/types';
import { t } from '@/lib/i18n';
import { notificationPath } from '@/lib/push/notification';

let mockClient: Partial<MobileClient> | undefined;
let mockCapabilities: string[] = ['webApproval'];

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));
jest.mock('expo-router', () => ({
  router: { push: jest.fn() },
  useLocalSearchParams: () => ({ hostId: 'h1' }),
  useFocusEffect: (effect: () => void) => require('react').useEffect(effect, [effect]),
}));
jest.mock('react-native-safe-area-context', () => ({ useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }) }));
jest.mock('@/hooks/use-capabilities', () => ({ useCapabilities: () => mockCapabilities }));
jest.mock('@/components/icons', () => ({ Icon: () => null }));
jest.mock('@/store/live', () => ({ ...jest.requireActual('@/store/live'), useHostClient: () => mockClient }));

import { READ_FIRST_MS, WebApprovalRoot, WebApprovalRow } from '@/components/web-approval';
import { useHostsStore, type PairedHost } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useToastStore } from '@/store/toast';
import { parseWaiting, useWebApprovalsStore } from '@/store/web-approvals';
import WebApprovalScreen from '../../app/host/[hostId]/web-approval';

const answer = (id = 'ask-1', over: Record<string, unknown> = {}): MobileWebApprovals => ({
  protocol: 1,
  computer: 'Studio',
  approvals: [
    {
      id,
      name: 'Web test',
      secondsLeft: 40,
      access: { read: true, execute: true, respond: false, settings: false },
      workspaces: [{ name: 'Site', path: '/w/site' }],
      bots: ['kong'],
      ...over,
    },
  ],
});
const nobody: MobileWebApprovals = { protocol: 1, computer: 'Studio', approvals: [] };

let served: MobileWebApprovals;
let notify: (event: { scope: string; revision: number }) => void;
let link: (state: 'ready' | 'closed') => void;
const read = jest.fn(async () => served);
const reply = jest.fn(async (_id: string, _verb: string) => ({ ok: true }));
let renderer: ReactTestRenderer;

const settle = () => act(async () => jest.advanceTimersByTime(0));
const render = async (what: ReactElement = createElement(WebApprovalRoot)) => {
  await act(async () => {
    renderer = TestRenderer.create(what);
  });
  await settle();
};
const button = (label: string) => renderer.root.findAll((n) => n.props.accessibilityRole === 'button' && typeof n.type !== 'string' && n.props.label === undefined && n.findAll((c) => c.props.children === label).length > 0)[0]!;
const allow = () => button(t('settings.mobileRemote.approval.allow'));
const deny = () => button(t('settings.mobileRemote.approval.refuse'));
const cards = () => renderer.root.findAll((n) => typeof n.type === 'string' && n.props.testID === 'web-approval').length;
const seeCard = async () => {
  act(() => renderer.root.findAll((n) => typeof n.type === 'string' && n.props.testID === 'web-approval')[0]!.props.onLayout());
  await act(async () => jest.advanceTimersByTime(READ_FIRST_MS));
};
const toasts = () => JSON.stringify(useToastStore.getState());

beforeEach(() => {
  jest.useFakeTimers();
  read.mockClear();
  reply.mockReset().mockResolvedValue({ ok: true });
  served = answer();
  mockCapabilities = ['webApproval'];
  mockClient = {
    webApprovals: read,
    answerWebApproval: reply,
    onNotify: (listener) => ((notify = listener as typeof notify), () => undefined),
    onStateChange: (listener) => ((link = listener as typeof link), () => undefined),
  };
  useHostsStore.setState({ hosts: [{ id: 'h1', name: 'Studio' } as PairedHost], loaded: true });
  useWebApprovalsStore.setState({ waiting: {}, closed: {}, screen: undefined });
  useLiveStore.setState({ states: {} });
});
afterEach(() => {
  act(() => renderer?.unmount());
  jest.useRealTimers();
});

describe('a new browser allowed on the phone (MC-393)', () => {
  it('asks for the list and answers with yes or no and nothing else', async () => {
    const calls: unknown[][] = [];
    const channel: RelayChannel = {
      request: async (...args) => (calls.push(args.slice(0, 3)), { status: 200, body: nobody }),
      onNotify: () => () => undefined,
    };
    const client = createClient(channel);
    await client.webApprovals();
    await client.answerWebApproval('a/b', 'allow');
    await client.answerWebApproval('c', 'deny');
    expect(calls).toEqual([
      ['GET', '/m1/web-approvals', undefined],
      ['POST', '/m1/web-approvals/a%2Fb/allow', {}],
      ['POST', '/m1/web-approvals/c/deny', {}],
    ]);
  });

  it('never shows a browser without an id or with no time left', () => {
    expect(parseWaiting(answer(), 1_000)).toMatchObject({ id: 'ask-1', computer: 'Studio', until: 41_000 });
    for (const over of [
      { secondsLeft: 0 },
      { secondsLeft: 'x' },
      { id: '' },
    ]) {
      expect(parseWaiting(answer('ask-1', over), 0)).toBeUndefined();
    }
    expect(parseWaiting(nobody, 0)).toBeUndefined();
    expect(parseWaiting(undefined, 0)).toBeUndefined();
    // A grant it cannot read is not one it claims.
    expect(parseWaiting(answer('a', { access: null, workspaces: [null, 3], bots: 'kong' }), 0)).toMatchObject({
      access: { read: false, execute: false, respond: false, settings: false },
      workspaces: [],
      bots: [],
    });
  });

  it('opens when the host says so, and allows only after the card was on screen a moment', async () => {
    served = nobody;
    await render();
    expect(cards()).toBe(0);
    served = answer();
    await act(async () => notify({ scope: 'state', revision: 2 }));
    expect(read).toHaveBeenCalledTimes(1);
    await act(async () => notify({ scope: 'webApprovals', revision: 2 }));
    expect(cards()).toBe(1);
    const words = JSON.stringify(renderer.toJSON());
    for (const shown of [
      t('settings.web.approveName', { name: 'Web test' }),
      t('settings.web.verify'),
      t('settings.web.execute'),
      'Site · /w/site',
      '@kong',
      t('phone.webApproval.seconds', { count: 40 }),
    ]) {
      expect(words).toContain(shown);
    }
    expect(words).not.toContain(t('settings.web.respond'));

    expect(allow().props.disabled).toBe(true);
    expect(deny().props.disabled).toBe(false);
    await act(async () => jest.advanceTimersByTime(5_000));
    expect(allow().props.disabled).toBe(true);
    await seeCard();
    expect(allow().props.disabled).toBe(false);
    served = nobody;
    await act(async () => {
      allow().props.onPress();
      allow().props.onPress();
    });
    expect(reply.mock.calls).toEqual([['ask-1', 'allow']]);
    expect(cards()).toBe(0);
    expect(toasts()).toContain(t('phone.webApproval.allowed'));
  });

  it('goes away when the computer answered, when the time ran out, and says a late answer did not count', async () => {
    await render();
    expect(cards()).toBe(1);
    served = nobody;
    await act(async () => notify({ scope: 'webApprovals', revision: 3 }));
    expect(cards()).toBe(0);

    served = answer('ask-2');
    await act(async () => link('ready'));
    expect(cards()).toBe(1);
    await act(async () => jest.advanceTimersByTime(40_000));
    expect(cards()).toBe(0);

    served = answer('ask-3');
    await act(async () => notify({ scope: 'webApprovals', revision: 4 }));
    served = nobody;
    reply.mockRejectedValueOnce(new ApiError(404, 'gone', 'gone'));
    await act(async () => deny().props.onPress());
    expect(reply).toHaveBeenLastCalledWith('ask-3', 'deny');
    expect(cards()).toBe(0);
    expect(toasts()).toContain(t('phone.webApproval.late'));
  });

  it('starts over for the next browser, and a closed sheet answers nothing and stays on the alerts tab', async () => {
    await render();
    await seeCard();
    served = answer('ask-2');
    await act(async () => notify({ scope: 'webApprovals', revision: 5 }));
    expect(allow().props.disabled).toBe(true);
    act(() => useWebApprovalsStore.getState().close('h1', 'ask-2'));
    expect(cards()).toBe(0);
    expect(reply).not.toHaveBeenCalled();
    await act(async () => notify({ scope: 'webApprovals', revision: 6 }));
    expect(cards()).toBe(0);
    act(() => renderer.unmount());
    await render(createElement(WebApprovalRow, { hostId: 'h1' }));
    expect(JSON.stringify(renderer.toJSON())).toContain(t('phone.webApproval.title'));
    expect(JSON.stringify(renderer.toJSON())).not.toContain(t('settings.mobileRemote.approval.allow'));
  });

  it('keeps a newer browser when an older ask is dropped, and forgets the browser of a removed computer', async () => {
    const store = useWebApprovalsStore.getState();
    store.set('h1', parseWaiting(answer('ask-new'), Date.now()));
    store.set('h2', parseWaiting(answer(), Date.now()));
    store.drop('h1', 'ask-old');
    expect(useWebApprovalsStore.getState().waiting['h1']?.id).toBe('ask-new');
    store.close('h1', 'ask-new');
    await act(async () => useHostsStore.getState().removeHost('h1'));
    expect(Object.keys(useWebApprovalsStore.getState().waiting)).toEqual(['h2']);
    expect(useWebApprovalsStore.getState().closed).toEqual({});
  });

  it('asks nothing of a host without the capability', async () => {
    mockCapabilities = ['bots'];
    await render();
    expect(read).not.toHaveBeenCalled();
    expect(cards()).toBe(0);
  });

  it('opens its own screen from the push, which says when nobody waits any more', async () => {
    expect(notificationPath({ storageId: 'h 1', sessionId: 'web-approval', kind: 'permission' })).toBe('/host/h%201/web-approval');
    await render(createElement(WebApprovalScreen));
    expect(JSON.stringify(renderer.toJSON())).toContain(t('phone.webApproval.none'));
    // The screen holds the card itself, so the sheet stays away.
    expect(useWebApprovalsStore.getState().screen).toBe('h1');
    act(() => useWebApprovalsStore.getState().set('h1', parseWaiting(answer(), Date.now())));
    expect(cards()).toBe(1);
    expect(allow().props.disabled).toBe(true);
    const card = renderer.root.findAll((n) => typeof n.type === 'string' && n.props.testID === 'web-approval')[0]!;
    expect(StyleSheet.flatten(card.props.style).borderLeftWidth).toBeUndefined();
  });
});
