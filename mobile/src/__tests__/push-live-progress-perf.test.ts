/**
 * Performance regression tests for Android live-progress notifications:
 * 1. `ensureChannels` caches and coalesces channel setup across repeated/concurrent `displayLiveProgress`
 *    ticks (avoiding 5x Binder/Notifee IPCs per tick), refreshes once on locale change, and retries after error.
 * 2. `PushRoot` short-circuits live store updates when live progress is disabled so streaming updates
 *    cause zero repeated `cancelAll` JNI storms, and resumes cleanly when re-enabled.
 */

import type TestRendererType from 'react-test-renderer';

jest.mock('@react-native-firebase/messaging', () => ({
  getMessaging: jest.fn(() => ({ name: 'messaging' })),
  getToken: jest.fn(async () => 'fcm-token-perf'),
  onMessage: jest.fn(() => () => undefined),
  onTokenRefresh: jest.fn(() => () => undefined),
  setAutoInitEnabled: jest.fn(async () => undefined),
}));

jest.mock('react-native-notify-kit', () => ({
  __esModule: true,
  default: {
    createChannel: jest.fn(async () => 'channel'),
    displayNotification: jest.fn(async () => 'shown'),
    cancelNotification: jest.fn(async () => undefined),
    getInitialNotification: jest.fn(async () => null),
    onForegroundEvent: jest.fn(() => () => undefined),
    requestPermission: jest.fn(async () => ({ authorizationStatus: 1 })),
  },
  AndroidImportance: { MIN: 1, LOW: 2, DEFAULT: 3, HIGH: 4 },
  AndroidVisibility: { PRIVATE: 0, PUBLIC: 1, SECRET: -1 },
  EventType: { DISMISSED: 0, PRESS: 1, ACTION_PRESS: 2 },
}));

jest.mock('react-native', () => ({
  Platform: { OS: 'android', Version: 35 },
  PermissionsAndroid: { request: jest.fn(async () => 'granted'), PERMISSIONS: { POST_NOTIFICATIONS: 'post' } },
  AppState: { currentState: 'active', addEventListener: jest.fn(() => ({ remove: jest.fn() })) },
}));

jest.mock('expo-router', () => ({
  router: { push: jest.fn() },
}));

jest.mock('expo', () => ({
  requireOptionalNativeModule: jest.fn(() => null),
}));

jest.mock('expo-secure-store', () => {
  const items = new Map<string, string>();
  return {
    items,
    getItemAsync: jest.fn(async (key: string) => items.get(key) ?? null),
    setItemAsync: jest.fn(async (key: string, value: string) => void items.set(key, value)),
    deleteItemAsync: jest.fn(async (key: string) => void items.delete(key)),
  };
});

jest.mock('expo-file-system', () => {
  const files = new Map<string, string>();
  class File {
    private readonly uri: string;
    constructor(...parts: string[]) {
      this.uri = parts.join('/');
    }
    get exists(): boolean {
      return files.has(this.uri);
    }
    create(): void {
      files.set(this.uri, '');
    }
    write(text: string): void {
      files.set(this.uri, text);
    }
    async text(): Promise<string> {
      return files.get(this.uri) ?? '';
    }
    delete(): void {
      files.delete(this.uri);
    }
    moveSync(to: File): void {
      files.set(to.uri, files.get(this.uri) ?? '');
      files.delete(this.uri);
    }
  }
  return { files, File, Paths: { document: 'document' } };
});

jest.mock('@/lib/push/device-lock', () => ({ isDeviceLocked: jest.fn(() => false) }));

jest.mock('@/lib/push/host-lease', () => {
  const fake = {
    state: {
      hosts: [] as Array<{ id: string; relayUrl: string }>,
      tokens: {} as Record<string, string>,
      clientIds: {} as Record<string, string>,
      clientId: '',
    },
    clients: {} as Record<string, unknown>,
  };
  return {
    fake,
    loadedHosts: jest.fn(async () => fake.state),
    withHostClient: jest.fn(async () => undefined),
  };
});

import type { MobileState } from '@/api/types';

(globalThis as { fetch?: unknown }).fetch = jest.fn();

const DEVICE_TOKEN = 't'.repeat(64);
const LIVE_KEY = 'mightyclaude.push.liveProgress.v1';

function installNativeMock() {
  const mod = {
    isSupported: jest.fn(() => true),
    supportsPromotedLiveUpdates: jest.fn(() => false),
    ensureChannel: jest.fn(() => true),
    showProgress: jest.fn(() => true),
    cancel: jest.fn(() => true),
    cancelAll: jest.fn(() => true),
  };
  (globalThis as { expo?: { modules?: Record<string, unknown> } }).expo = {
    modules: { MightyLiveProgress: mod },
  };
  return mod;
}

async function flushMicrotasks(rounds = 8): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    await Promise.resolve();
  }
}

function makeLiveState(text: string): MobileState {
  return {
    protocol: 1,
    revision: 1,
    hostName: 'Mac Studio',
    workspaces: [{ id: 'ws-1', name: 'Demo', path: '/tmp/demo' }],
    sessions: [
      {
        id: 'pane-1',
        workspaceId: 'ws-1',
        title: 'Streaming Task',
        kind: 'claude',
        provider: 'claude',
        model: 'sonnet',
        status: 'running',
        preview: { kind: 'assistant', text },
        pendingPermissions: 0,
        pendingQuestions: 0,
        revision: 1,
        queued: 0,
        terminal: false,
        updatedAt: '2026-12-02T03:00:05Z',
      },
    ],
  };
}

describe('Android live progress performance', () => {
  afterEach(() => {
    delete (globalThis as { expo?: unknown }).expo;
    jest.useRealTimers();
    const store = jest.requireMock('expo-secure-store') as { items: Map<string, string> };
    store.items.clear();
  });

  it('caches and coalesces channel setup across repeated and concurrent displayLiveProgress calls', async () => {
    jest.resetModules();
    const nativeMod = installNativeMock();
    const notifee = (
      jest.requireMock('react-native-notify-kit') as {
        default: { createChannel: jest.Mock; displayNotification: jest.Mock };
      }
    ).default;
    notifee.createChannel.mockReset().mockResolvedValue('channel');
    notifee.displayNotification.mockReset().mockResolvedValue('shown');

    const i18n = require('@/lib/i18n') as typeof import('@/lib/i18n');
    const liveProgress = require('@/lib/push/live-progress') as typeof import('@/lib/push/live-progress');
    const runtime = require('@/lib/push/runtime') as typeof import('@/lib/push/runtime');

    i18n.resetLanguage('ko');
    const specFor = (percent: number) =>
      liveProgress.buildLiveProgressSpec(
        {
          v: 1,
          id: `progress:pane-1:1:${percent}`,
          kind: 'progress',
          hostId: 'host-1',
          hostName: 'Mac Studio',
          workspace: 'demo',
          title: 'Build',
          summary: `Step ${percent}%`,
          sessionId: 'pane-1',
          progress: { percent, phase: 'working' },
          at: '2026-12-02T03:00:00Z',
        },
        'host-1',
      );

    // 5 concurrent ticks + 15 sequential ticks = 20 progress displays -> channels created ONCE (3 Notifee + 2 native).
    await Promise.all([10, 15, 20, 25, 30].map((pct) => runtime.displayLiveProgress(specFor(pct))));
    for (let pct = 35; pct <= 95; pct += 4) {
      await runtime.displayLiveProgress(specFor(pct));
    }

    expect(nativeMod.showProgress).toHaveBeenCalledTimes(21);
    expect(notifee.createChannel).toHaveBeenCalledTimes(3);
    expect(nativeMod.ensureChannel).toHaveBeenCalledTimes(2);

    // Changing language refreshes localized channel names once, then stays cached.
    i18n.resetLanguage('en');
    await runtime.displayLiveProgress(specFor(96));
    await runtime.displayLiveProgress(specFor(97));
    expect(notifee.createChannel).toHaveBeenCalledTimes(6);
    expect(nativeMod.ensureChannel).toHaveBeenCalledTimes(4);

    // If channel creation fails transiently on a locale change, the next call retries cleanly.
    i18n.resetLanguage('ja');
    notifee.createChannel.mockRejectedValueOnce(new Error('transient binder failure'));
    await expect(runtime.displayLiveProgress(specFor(98))).rejects.toThrow('transient binder failure');
    await runtime.displayLiveProgress(specFor(99));
    expect(nativeMod.ensureChannel).toHaveBeenCalledTimes(6);
    i18n.resetLanguage('ko');
  });

  it('PushRoot avoids repeated cancelAll JNI calls during high-frequency store updates while disabled', async () => {
    jest.resetModules();
    jest.useFakeTimers();
    const nativeMod = installNativeMock();
    const store = jest.requireMock('expo-secure-store') as { items: Map<string, string> };
    store.items.set(LIVE_KEY, JSON.stringify({ enabled: false }));

    const React = require('react') as typeof import('react');
    const TestRenderer = require('react-test-renderer') as typeof TestRendererType;
    const { act } = TestRenderer;
    const { useHostsStore } = require('@/store/hosts') as typeof import('@/store/hosts');
    const { useLiveStore } = require('@/store/live') as typeof import('@/store/live');
    const { useLoopsStore } = require('@/store/loops') as typeof import('@/store/loops');
    const { liveProgressSettings } = require('@/lib/push/live-progress-settings') as typeof import('@/lib/push/live-progress-settings');
    const { PushRoot } = require('@/components/push-root') as typeof import('@/components/push-root');

    useHostsStore.setState({
      hosts: [
        {
          id: 'host-1',
          name: 'Mac Studio',
          relayUrl: 'wss://relay.example',
          serverId: 's',
          hostPublicKeyB64: 'pk',
          hostId: 'host-1',
          appVersion: '1.0.0',
          pairedAt: '2026-12-02T00:00:00Z',
        },
      ],
      tokens: { 'host-1': DEVICE_TOKEN },
    });
    useLiveStore.setState({ states: { 'host-1': makeLiveState('initial') }, details: {} });
    useLoopsStore.setState({ hosts: {} });

    let renderer!: TestRendererType.ReactTestRenderer;
    await act(async () => {
      renderer = TestRenderer.create(React.createElement(PushRoot));
      await flushMicrotasks();
    });
    await act(async () => {
      jest.advanceTimersByTime(300);
      await flushMicrotasks();
    });

    // At most one initial cleanup while disabled (never double-clearing per reconcile).
    expect(nativeMod.cancelAll.mock.calls.length).toBeLessThanOrEqual(1);
    expect(nativeMod.showProgress).not.toHaveBeenCalled();

    const clearsAfterInit = nativeMod.cancelAll.mock.calls.length;

    // 25 streaming store updates while disabled must cause ZERO extra cancelAll / showProgress JNI calls.
    for (let i = 0; i < 25; i += 1) {
      await act(async () => {
        useLiveStore.setState({ states: { 'host-1': makeLiveState(`stream chunk ${i}`) }, details: {} });
        jest.advanceTimersByTime(300);
        await flushMicrotasks();
      });
    }
    expect(nativeMod.cancelAll).toHaveBeenCalledTimes(clearsAfterInit);
    expect(nativeMod.showProgress).not.toHaveBeenCalled();

    // Re-enabling immediately resumes live syncing.
    await act(async () => {
      await liveProgressSettings.setEnabled(true);
      jest.advanceTimersByTime(300);
      await flushMicrotasks();
    });
    expect(nativeMod.showProgress).toHaveBeenCalledTimes(1);

    await act(async () => {
      renderer.unmount();
      await flushMicrotasks();
    });
  });
});
