/**
 * Security & privacy regression tests for Android live-progress notifications:
 * 1. `showPush` awaits `liveProgressSettings.ready` on `completed`/`failed` pushes so a user's
 *    opt-out preference is never bypassed during a cold background FCM wake.
 * 2. `PushRoot` awaits both `liveProgressSettings.ready` and `workspaceMute.load(hostId)` before
 *    reconciling live cards so muted workspaces and opted-out users never leak live progress
 *    notifications onto the Android shade on app startup.
 */

import type TestRendererType from 'react-test-renderer';

jest.mock('@react-native-firebase/messaging', () => ({
  getMessaging: jest.fn(() => ({ name: 'messaging' })),
  getToken: jest.fn(async () => 'fcm-token-sec'),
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
  let customGet: ((key: string) => Promise<string | null>) | null = null;
  return {
    items,
    setCustomGet(fn: ((key: string) => Promise<string | null>) | null) {
      customGet = fn;
    },
    getItemAsync: jest.fn(async (key: string) => (customGet ? customGet(key) : (items.get(key) ?? null))),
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

import { chacha20poly1305 } from '@noble/ciphers/chacha';
import { toBase64Url, utf8Encode } from '@/api/relay/crypto';
import type { MobileState } from '@/api/types';
import { PUSH_INFO, PUSH_VERSION, pushKey } from '@/lib/push/seal';

(globalThis as { fetch?: unknown }).fetch = jest.fn();

const HANDLE = 'h'.repeat(43);
const DEVICE_TOKEN = 't'.repeat(64);
const CLIENT_ID = 'client-sec-test';
const LIVE_KEY = 'mightyclaude.push.liveProgress.v1';
const MUTED_PREFIX = 'mightyclaude.push.muted.v1.';

function sealMessage(message: Record<string, unknown>, nonceByte = 0x33): string {
  const nonce = new Uint8Array(12).fill(nonceByte);
  const key = pushKey(DEVICE_TOKEN, CLIENT_ID);
  const plaintext = utf8Encode(JSON.stringify(message));
  const ct = chacha20poly1305(key, nonce, utf8Encode(`${PUSH_INFO}:${HANDLE}`)).encrypt(plaintext);
  const out = new Uint8Array(1 + nonce.length + ct.length);
  out[0] = PUSH_VERSION;
  out.set(nonce, 1);
  out.set(ct, 1 + nonce.length);
  return toBase64Url(out);
}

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

function clearNativeMock(): void {
  delete (globalThis as { expo?: unknown }).expo;
}

function makeDeferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

async function flushMicrotasks(rounds = 8): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    await Promise.resolve();
  }
}

describe('Android live progress security & privacy enforcement', () => {
  afterEach(() => {
    clearNativeMock();
    jest.useRealTimers();
    const store = jest.requireMock('expo-secure-store') as {
      items: Map<string, string>;
      setCustomGet: (fn: ((key: string) => Promise<string | null>) | null) => void;
    };
    store.setCustomGet(null);
    store.items.clear();
  });

  it('showPush awaits liveProgressSettings.ready on completed pushes so cold-start opt-out is never bypassed', async () => {
    jest.resetModules();
    const nativeMod = installNativeMock();
    const store = jest.requireMock('expo-secure-store') as {
      items: Map<string, string>;
      setCustomGet: (fn: ((key: string) => Promise<string | null>) | null) => void;
    };
    const notifee = (
      jest.requireMock('react-native-notify-kit') as {
        default: { displayNotification: jest.Mock; createChannel: jest.Mock; cancelNotification: jest.Mock };
      }
    ).default;
    notifee.displayNotification.mockClear();
    notifee.createChannel.mockClear();

    const lease = (jest.requireMock('@/lib/push/host-lease') as {
      fake: {
        state: {
          hosts: Array<{ id: string; relayUrl: string }>;
          tokens: Record<string, string>;
          clientIds: Record<string, string>;
          clientId: string;
        };
      };
    }).fake;
    lease.state = {
      hosts: [{ id: 'host-1', relayUrl: 'wss://relay.example' }],
      tokens: { 'host-1': DEVICE_TOKEN },
      clientIds: { 'host-1': CLIENT_ID },
      clientId: CLIENT_ID,
    };
    store.items.set(
      'mightyclaude.push.v1.host-1',
      JSON.stringify({ handle: HANDLE, secret: 's'.repeat(43), relayUrl: 'wss://relay.example', fcmToken: 'fcm' }),
    );

    // Simulate slow SecureStore read for liveProgressSettings returning `{ enabled: false }`
    // while `pushSettings` resolves immediately.
    const liveSettingRead = makeDeferred<string | null>();
    store.setCustomGet(async (key: string) => {
      if (key === LIVE_KEY) return liveSettingRead.promise;
      return store.items.get(key) ?? null;
    });

    const runtime = require('@/lib/push/runtime') as typeof import('@/lib/push/runtime');

    const envelope = sealMessage({
      v: 1,
      id: 'run:pane-1:1:completed',
      kind: 'completed',
      hostId: 'host-1',
      hostName: 'Mac Studio',
      workspace: 'demo',
      title: 'Private Task',
      summary: 'Finished',
      sessionId: 'pane-1',
      at: '2026-12-02T03:00:00Z',
    });

    const pending = runtime.showPush({ data: { v: '1', h: HANDLE, p: envelope } });
    await flushMicrotasks();

    // While liveProgressSettings is still loading, native live card MUST NOT have been shown yet.
    expect(nativeMod.showProgress).not.toHaveBeenCalled();

    // Resolve SecureStore with user opt-out `{ enabled: false }`.
    liveSettingRead.resolve(JSON.stringify({ enabled: false }));
    await pending;

    // Opt-out respected: native live card is never shown; standard notification is used instead.
    expect(nativeMod.showProgress).not.toHaveBeenCalled();
    expect(notifee.displayNotification).toHaveBeenCalledTimes(1);
  });

  it('PushRoot loads persisted muted workspaces before syncing Android live progress cards on cold start', async () => {
    jest.resetModules();
    jest.useFakeTimers();
    const nativeMod = installNativeMock();
    const store = jest.requireMock('expo-secure-store') as {
      items: Map<string, string>;
      setCustomGet: (fn: ((key: string) => Promise<string | null>) | null) => void;
    };
    // Muted workspace persisted in SecureStore, NOT yet loaded into workspaceMute's in-memory cache.
    store.items.set(`${MUTED_PREFIX}host-1`, JSON.stringify(['ws-secret']));
    store.items.set(LIVE_KEY, JSON.stringify({ enabled: true }));

    const React = require('react') as typeof import('react');
    const TestRenderer = require('react-test-renderer') as typeof TestRendererType;
    const { act } = TestRenderer;
    const { useHostsStore } = require('@/store/hosts') as typeof import('@/store/hosts');
    const { useLiveStore } = require('@/store/live') as typeof import('@/store/live');
    const { useLoopsStore } = require('@/store/loops') as typeof import('@/store/loops');
    const { PushRoot } = require('@/components/push-root') as typeof import('@/components/push-root');

    const state: MobileState = {
      protocol: 1,
      revision: 1,
      hostName: 'Mac Studio',
      workspaces: [
        { id: 'ws-secret', name: 'Confidential', path: '/tmp/secret' },
        { id: 'ws-public', name: 'Public', path: '/tmp/public' },
      ],
      sessions: [
        {
          id: 'pane-secret',
          workspaceId: 'ws-secret',
          title: 'Secret Session',
          kind: 'claude',
          provider: 'claude',
          model: 'sonnet',
          status: 'running',
          preview: { kind: 'assistant', text: 'Working on secret data' },
          pendingPermissions: 0,
          pendingQuestions: 0,
          revision: 1,
          queued: 0,
          terminal: false,
          updatedAt: '2026-12-02T03:00:05Z',
        },
        {
          id: 'pane-public',
          workspaceId: 'ws-public',
          title: 'Public Session',
          kind: 'claude',
          provider: 'claude',
          model: 'sonnet',
          status: 'running',
          preview: { kind: 'assistant', text: 'Running public build' },
          pendingPermissions: 0,
          pendingQuestions: 0,
          revision: 1,
          queued: 0,
          terminal: false,
          updatedAt: '2026-12-02T03:00:04Z',
        },
      ],
    };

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
    useLiveStore.setState({ states: { 'host-1': state }, details: {} });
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

    const shownIds = nativeMod.showProgress.mock.calls.map(
      (call: unknown[]) => (call[0] as { id: string }).id,
    );
    expect(shownIds).not.toContain('live:host-1:pane-secret');
    expect(shownIds).toContain('live:host-1:pane-public');

    await act(async () => {
      renderer.unmount();
      await flushMicrotasks();
    });
  });

  it('PushRoot does not display live progress cards before slow liveProgressSettings.ready resolves to disabled', async () => {
    jest.resetModules();
    jest.useFakeTimers();
    const nativeMod = installNativeMock();
    const store = jest.requireMock('expo-secure-store') as {
      items: Map<string, string>;
      setCustomGet: (fn: ((key: string) => Promise<string | null>) | null) => void;
    };
    const liveSettingRead = makeDeferred<string | null>();
    store.setCustomGet(async (key: string) => {
      if (key === LIVE_KEY) return liveSettingRead.promise;
      return store.items.get(key) ?? null;
    });

    const React = require('react') as typeof import('react');
    const TestRenderer = require('react-test-renderer') as typeof TestRendererType;
    const { act } = TestRenderer;
    const { useHostsStore } = require('@/store/hosts') as typeof import('@/store/hosts');
    const { useLiveStore } = require('@/store/live') as typeof import('@/store/live');
    const { useLoopsStore } = require('@/store/loops') as typeof import('@/store/loops');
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
    useLiveStore.setState({ states: {}, details: {} });
    useLoopsStore.setState({ hosts: {} });

    let renderer!: TestRendererType.ReactTestRenderer;
    await act(async () => {
      renderer = TestRenderer.create(React.createElement(PushRoot));
      await flushMicrotasks();
    });

    // Live store updates BEFORE liveProgressSettings.ready resolves.
    await act(async () => {
      useLiveStore.setState({
        states: {
          'host-1': {
            protocol: 1,
            revision: 1,
            hostName: 'Mac Studio',
            workspaces: [{ id: 'ws-1', name: 'Demo', path: '/tmp/demo' }],
            sessions: [
              {
                id: 'pane-1',
                workspaceId: 'ws-1',
                title: 'Opted Out Task',
                kind: 'claude',
                provider: 'claude',
                model: 'sonnet',
                status: 'running',
                preview: { kind: 'assistant', text: 'Should not show' },
                pendingPermissions: 0,
                pendingQuestions: 0,
                revision: 1,
                queued: 0,
                terminal: false,
                updatedAt: '2026-12-02T03:00:05Z',
              },
            ],
          },
        },
        details: {},
      });
      jest.advanceTimersByTime(300);
      await flushMicrotasks();
    });

    // Must not flash a card while SecureStore is still loading.
    expect(nativeMod.showProgress).not.toHaveBeenCalled();

    // Once SecureStore resolves `{ enabled: false }`, still no card is shown.
    await act(async () => {
      liveSettingRead.resolve(JSON.stringify({ enabled: false }));
      jest.advanceTimersByTime(300);
      await flushMicrotasks();
    });
    expect(nativeMod.showProgress).not.toHaveBeenCalled();

    await act(async () => {
      renderer.unmount();
      await flushMicrotasks();
    });
  });
});
