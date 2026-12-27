// MC-255: the bottom bar gives 루프 the emphasised tab and hides 봇 (a beta) until 설정 turns it on.
import React from 'react';
import renderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import type { MobileLoop, MobileSessionSummary } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';

type ScreenProps = { name: string; options: Record<string, unknown> };
const mockScreens: ScreenProps[] = [];

jest.mock('expo-router/js-tabs', () => {
  const ReactLib = require('react');
  function Tabs({ children }: { children: React.ReactNode }) {
    return ReactLib.createElement(ReactLib.Fragment, null, children);
  }
  Tabs.Screen = (props: ScreenProps) => {
    mockScreens.push(props);
    return null;
  };
  return { Tabs };
});

jest.mock('expo-router', () => ({
  router: { push: jest.fn(), replace: jest.fn() },
  useFocusEffect: () => undefined,
}));

jest.mock('expo-secure-store', () => ({
  getItemAsync: async () => null,
  setItemAsync: async () => undefined,
  deleteItemAsync: async () => undefined,
}));

jest.mock('@/api/client', () => ({ peekHostConnection: () => undefined }));
jest.mock('@/api/relay/foreground', () => ({ appForeground: { subscribe: () => () => undefined } }));
jest.mock('@/components/host-poller', () => ({ HostPoller: () => null }));
jest.mock('@/components/bots-poller', () => ({ BotsPoller: () => null }));
jest.mock('@/components/loops-poller', () => ({ LoopsPoller: () => null }));
jest.mock('@/components/icons', () => ({ Icon: () => null }));

jest.mock('@/store/hosts', () => {
  const state = {
    hosts: [{ id: 'h1', name: 'Mac' }],
    loaded: true,
    status: {},
    refreshAll: async () => undefined,
    refreshReachability: async () => undefined,
  };
  const useHostsStore = (sel: (s: typeof state) => unknown) => sel(state);
  useHostsStore.getState = () => state;
  useHostsStore.subscribe = () => () => undefined;
  return { useHostsStore, onHostRemoved: () => () => undefined };
});

import { parseBots } from '@/lib/bots';
import { useBotsStore } from '@/store/bots';
import { useLiveStore } from '@/store/live';
import { useDashboardStore } from '@/store/dashboard';
import { useLoopsStore } from '@/store/loops';
import { tabSettings } from '@/lib/tab-settings';
import TabsLayout from '../../app/(tabs)/_layout';

function loop(id: string, state: MobileLoop['state']): MobileLoop {
  return { id, title: id, state } as unknown as MobileLoop;
}

function screens(): Record<string, Record<string, unknown>> {
  return Object.fromEntries(mockScreens.map((screen) => [screen.name, screen.options]));
}

function render(): ReactTestRenderer {
  mockScreens.length = 0;
  let tree!: ReactTestRenderer;
  act(() => {
    tree = renderer.create(React.createElement(TabsLayout));
  });
  return tree;
}

beforeEach(() => {
  resetLanguage('ko');
  useLoopsStore.setState({ hosts: {} });
  useLiveStore.setState({ states: {} });
  useBotsStore.setState({ hosts: {} });
  useDashboardStore.setState({ polls: {} });
});

describe('the bottom tab bar (MC-255)', () => {
  it('puts 루프 second, after 현황, and hides 봇 by default', async () => {
    await tabSettings.ready;
    const tree = render();
    expect(mockScreens.map((screen) => screen.name)).toEqual(['index', 'loops', 'alerts', 'bots', 'hosts']);
    expect(screens().loops?.title).toBe(t('loop.ui.tab'));
    expect(screens().bots?.href).toBeNull();
    act(() => tree.unmount());
  });

  it('shows 봇 once 설정 turns it on, and hides it again when turned off', async () => {
    await act(async () => {
      await tabSettings.setShowBots(true);
    });
    let tree = render();
    expect(screens().bots?.href).toBeUndefined();
    act(() => tree.unmount());
    await act(async () => {
      await tabSettings.setShowBots(false);
    });
    tree = render();
    expect(screens().bots?.href).toBeNull();
    act(() => tree.unmount());
  });

  it('badges 루프 with the loops waiting on the user, not 봇', () => {
    useLoopsStore.setState({
      hosts: {
        h1: {
          loading: false,
          data: { enabled: true, loops: [loop('a', 'paused'), loop('b', 'running')] },
        },
      },
    } as never);
    const tree = render();
    expect(screens().loops?.tabBarBadge).toBe(1);
    expect(screens().loops?.tabBarAccessibilityLabel).toBe(t('phone.tabs.loopsLabel', { count: 1 }));
    expect(screens().bots?.tabBarBadge).toBeUndefined();
    act(() => tree.unmount());
  });

  it('badges only live requests and keeps them when a notification dot clears', () => {
    const pane: MobileSessionSummary = {
      id: 'pane', workspaceId: 'w', title: 'Login', kind: 'claude', provider: 'claude', model: 'opus', status: 'running',
      revision: 1, terminal: false, pendingPermissions: 1, pendingQuestions: 2, queued: 0, updatedAt: '2026-12-25T01:59:00Z',
    };
    const page = (revision: number, session: MobileSessionSummary) => {
      useLiveStore.setState({ states: { h1: { protocol: 1, hostName: 'Mac', revision, workspaces: [], sessions: [session] } } });
    };
    page(1, { ...pane, attention: { kind: 'question', text: 'Ready?', at: pane.updatedAt } });
    const tree = render();
    expect(screens().alerts?.tabBarBadge).toBeUndefined();
    const online = { current: true, loading: false, needsRepair: false };
    act(() => useDashboardStore.getState().setPoll('h1', online));
    expect(screens().alerts?.tabBarBadge).toBe(3);
    act(() => page(2, pane));
    expect(screens().alerts?.tabBarBadge).toBe(3);
    act(() => page(3, { ...pane, pendingQuestions: 1 }));
    expect(screens().alerts?.tabBarBadge).toBe(2);
    const approval = { id: 'a', rule: 'On issue', type: 'github', subject: 'Check it', what: 'run', at: '2026-12-25T02:59:00Z' };
    act(() => useBotsStore.getState().apply('h1', parseBots({ approvals: [approval, approval] }), undefined));
    expect(screens().bots?.tabBarBadge).toBe(1);
    expect(screens().alerts?.tabBarBadge).toBe(2);
    act(() => page(4, { ...pane, attention: { kind: 'approval', text: 'Seen', at: pane.updatedAt }, pendingPermissions: 0, pendingQuestions: 0 }));
    expect(screens().alerts?.tabBarBadge).toBeUndefined();
    act(() => page(5, pane));
    act(() => useDashboardStore.getState().setPoll('h1', { ...online, current: false }));
    expect(screens().bots?.tabBarBadge).toBeUndefined();
    expect(screens().alerts?.tabBarBadge).toBeUndefined();
    act(() => tree.unmount());
  });

  it('draws the 루프 mark on a pill, solid while 루프 is open', () => {
    const tree = render();
    const icon = screens().loops?.tabBarIcon as (props: { focused: boolean; color: string; size: number }) => React.ReactElement;
    let mark!: ReactTestRenderer;
    act(() => {
      mark = renderer.create(icon({ focused: false, color: '', size: 24 }));
    });
    const idle = mark.root.findByProps({ testID: 'loops-tab-mark' }).props.style;
    act(() => {
      mark.update(icon({ focused: true, color: '', size: 24 }));
    });
    const open = mark.root.findByProps({ testID: 'loops-tab-mark' }).props.style;
    expect(JSON.stringify(idle)).not.toEqual(JSON.stringify(open));
    act(() => mark.unmount());
    act(() => tree.unmount());
  });
});
