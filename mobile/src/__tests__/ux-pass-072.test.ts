import React from 'react';
import renderer, { act, type ReactTestRenderer } from 'react-test-renderer';
import { resetLanguage } from '@/lib/i18n';

const mockReplace = jest.fn();
let mockParams: { view?: string } = { view: 'reports' };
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

import { SegmentedControl } from '@/components/ui';
import BotsTab from '../../app/(tabs)/bots';

let tree: ReactTestRenderer | undefined;
afterEach(() => {
  act(() => tree?.unmount());
  tree = undefined;
  focusCallbacks.length = 0;
});

beforeAll(() => resetLanguage('en'));
afterAll(() => resetLanguage());

describe('ux pass 0.7.2 mobile fixes', () => {
  it('preserves manual segmented-control toggle when returning to BotsTab with unchanged params', () => {
    mockReplace.mockClear();
    focusCallbacks.length = 0;
    mockParams = { view: 'reports' };

    act(() => {
      tree = renderer.create(React.createElement(BotsTab));
    });

    const control = tree!.root.findByType(SegmentedControl);
    expect(control.props.value).toBe('reports');

    act(() => {
      control.props.onChange('bots');
    });
    expect(tree!.root.findByType(SegmentedControl).props.value).toBe('bots');

    // Switching away and returning focuses BotsTab again without changing params.view.
    act(() => {
      focusCallbacks[focusCallbacks.length - 1]!();
    });
    expect(tree!.root.findByType(SegmentedControl).props.value).toBe('bots');
  });

  it('continues redirecting legacy /bots?view=loops links on repeat focus', () => {
    mockReplace.mockClear();
    focusCallbacks.length = 0;
    mockParams = { view: 'loops' };
    act(() => {
      tree = renderer.create(React.createElement(BotsTab));
    });
    act(() => {
      focusCallbacks[focusCallbacks.length - 1]!();
      focusCallbacks[focusCallbacks.length - 1]!();
    });
    expect(mockReplace).toHaveBeenCalledTimes(2);
    expect(mockReplace).toHaveBeenCalledWith('/loops');
  });
});
