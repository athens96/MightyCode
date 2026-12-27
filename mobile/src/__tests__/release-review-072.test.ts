import React from 'react';
import renderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { resetLanguage } from '@/lib/i18n';

const mockReplace = jest.fn();
let mockParams: { view?: string } = { view: 'loops' };
const focusCallbacks: Array<() => void> = [];

jest.mock('expo-router', () => ({
  router: { replace: (...args: unknown[]) => mockReplace(...args), push: jest.fn() },
  useLocalSearchParams: () => mockParams,
  useFocusEffect: (cb: () => void) => {
    focusCallbacks.push(cb);
  },
}));

jest.mock('react-native-safe-area-context', () => ({
  useSafeAreaInsets: () => ({ top: 0, bottom: 0, left: 0, right: 0 }),
}));

jest.mock('@/store/bots', () => {
  const state = { hosts: {} as Record<string, unknown> };
  const useBotsStore = (sel: (s: typeof state) => unknown) => sel(state);
  useBotsStore.getState = () => state;
  return { useBotsStore, refreshBots: jest.fn(), resolveApproval: jest.fn() };
});

jest.mock('@/store/dashboard', () => ({
  useDashboardStore: (sel: (s: { byHost: Record<string, unknown>; polls: Record<string, unknown> }) => unknown) =>
    sel({ byHost: {}, polls: {} }),
}));

jest.mock('@/store/hosts', () => {
  const state = { hosts: [{ id: 'h1', name: 'Studio Mac' }], loaded: true };
  const useHostsStore = (sel: (s: typeof state) => unknown) => sel(state);
  return { useHostsStore, onHostRemoved: () => () => undefined };
});

jest.mock('@/store/live', () => ({
  useLiveStore: (sel: (s: { states: Record<string, unknown> }) => unknown) => sel({ states: {} }),
  useHostState: () => undefined,
  useHostClient: () => undefined,
}));

jest.mock('@/api/client', () => ({
  peekHostConnection: () => undefined,
}));

jest.mock('@/store/toast', () => ({
  showToast: jest.fn(),
}));

import { PauseAllCard } from '@/components/bots';
import BotsTab from '../../app/(tabs)/bots';

let tree: ReactTestRenderer | undefined;
afterEach(() => {
  act(() => tree?.unmount());
  tree = undefined;
  focusCallbacks.length = 0;
});

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());

describe('release review 0.7.2 mobile fixes', () => {
  it('keeps hostName visible on PauseAllCard when paused is true', () => {
    act(() => {
      tree = renderer.create(React.createElement(PauseAllCard, { hostId: 'h1', hostName: 'Studio Mac', paused: true }));
    });
    const text = tree!.root
      .findAllByType('Text' as React.ElementType)
      .map((node) => node.props.children)
      .flat()
      .join(' ');
    expect(text).toContain('Studio Mac');
  });

  it('re-triggers /bots?view=loops redirect on repeat focus via useFocusEffect', () => {
    mockReplace.mockClear();
    focusCallbacks.length = 0;
    mockParams = { view: 'loops' };
    act(() => {
      tree = renderer.create(React.createElement(BotsTab));
    });
    expect(focusCallbacks.length).toBeGreaterThan(0);
    act(() => {
      focusCallbacks[focusCallbacks.length - 1]!();
    });
    expect(mockReplace).toHaveBeenCalledWith('/loops');

    // Simulate returning to /bots?view=loops a second time with unchanged params.
    act(() => {
      focusCallbacks[focusCallbacks.length - 1]!();
    });
    expect(mockReplace).toHaveBeenCalledTimes(2);
  });
});
