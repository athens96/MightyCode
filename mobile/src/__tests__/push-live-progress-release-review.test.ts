import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

jest.mock('@react-native-firebase/messaging', () => ({
  getMessaging: jest.fn(() => ({ name: 'messaging' })),
  getToken: jest.fn(async () => 'fcm-token-1'),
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
    requestPermission: jest.fn(async () => ({ authorizationStatus: 1 })),
  },
  AndroidImportance: { MIN: 1, LOW: 2, DEFAULT: 3, HIGH: 4 },
  AndroidVisibility: { PRIVATE: 0, PUBLIC: 1, SECRET: -1 },
  EventType: { DISMISSED: 0, PRESS: 1, ACTION_PRESS: 2 },
}));
jest.mock('react-native', () => ({
  Platform: { OS: 'android', Version: 36 },
  PermissionsAndroid: { request: jest.fn(async () => 'granted'), PERMISSIONS: { POST_NOTIFICATIONS: 'post' } },
  AppState: { currentState: 'active', addEventListener: jest.fn(() => ({ remove: jest.fn() })) },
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
    withHostClient: jest.fn(async (id: string, use: (client: unknown, signal: AbortSignal) => Promise<unknown>) => {
      const client = fake.clients[id];
      if (!client) throw new Error('unknown host');
      return use(client, new AbortController().signal);
    }),
  };
});

import { chacha20poly1305 } from '@noble/ciphers/chacha';
import { toBase64Url, utf8Encode } from '@/api/relay/crypto';
import type { MobileLoop, MobileSessionDetail, MobileSessionSummary, MobileState } from '@/api/types';
import type { SecretStore } from '@/lib/host-secrets';
import { resetLanguage, t } from '@/lib/i18n';
import {
  buildLiveProgressFromLoop,
  buildLiveProgressFromSession,
  buildLiveProgressSpec,
  buildMilestones,
  buildSegments,
  buildSettledProgressSpec,
  CHANNEL_LIVE,
  hostGroupId,
  LIVE_NOTIFICATION_TAG,
  liveProgressSignature,
  liveSlotId,
  MAX_LIVE_NOTIFICATIONS,
  shortCriticalTextFor,
  sortKeyFor,
  type LiveProgressSpec,
} from '@/lib/push/live-progress';
import type { MightyLiveProgressNativeModule, NativeLiveProgressPayload } from '@/lib/push/live-progress-native';
import {
  createLiveProgressSettings,
  DEFAULT_LIVE_PROGRESS_SETTINGS,
  LIVE_PROGRESS_SETTINGS_KEY,
  parseLiveProgressSettings,
} from '@/lib/push/live-progress-settings';
import { createLiveProgressSync, LIVE_SYNC_REFRESH_MS, type LiveSyncSnapshot } from '@/lib/push/live-sync';
import {
  parseAnyPushMessage,
  parsePushMessage,
  parsePushProgress,
  PUSH_PROGRESS_KIND,
  type LivePushMessage,
  type PushMessage,
} from '@/lib/push/message';
import { channelName, notificationVisualMeta } from '@/lib/push/notification';
import { PUSH_HANDLE_PREFIX } from '@/lib/push/registry';
import { PUSH_INFO, PUSH_VERSION, pushKey } from '@/lib/push/seal';

const { seal } = JSON.parse(readFileSync(resolve(__dirname, '../../../native/contracts/fixtures/push.json'), 'utf8')) as {
  seal: {
    deviceToken: string;
    clientId: string;
    handle: string;
    plaintext: string;
  };
};

(globalThis as { fetch?: unknown }).fetch = jest.fn();

function sealMessage(body: Record<string, unknown>, nonceByte = 0x55): string {
  const nonce = new Uint8Array(12).fill(nonceByte);
  const key = pushKey(seal.deviceToken, seal.clientId);
  const plaintext = utf8Encode(JSON.stringify(body));
  const ciphertext = chacha20poly1305(key, nonce, utf8Encode(`${PUSH_INFO}:${seal.handle}`)).encrypt(plaintext);
  const out = new Uint8Array(1 + nonce.length + ciphertext.length);
  out[0] = PUSH_VERSION;
  out.set(nonce, 1);
  out.set(ciphertext, 1 + nonce.length);
  return toBase64Url(out);
}

function makeNativeMock() {
  const shown: NativeLiveProgressPayload[] = [];
  const cancelled: Array<{ id: string; tag?: string | null }> = [];
  let cancelAllCount = 0;
  const mod: MightyLiveProgressNativeModule = {
    isSupported: jest.fn(() => true),
    supportsPromotedLiveUpdates: jest.fn(() => true),
    ensureChannel: jest.fn(() => true),
    showProgress: jest.fn((payload) => {
      shown.push(payload);
      return true;
    }),
    cancel: jest.fn((id, tag) => {
      cancelled.push({ id, tag });
      return true;
    }),
    cancelAll: jest.fn(() => {
      cancelAllCount += 1;
      return true;
    }),
  };
  return { mod, shown, cancelled, getCancelAllCount: () => cancelAllCount };
}

beforeAll(() => resetLanguage('ko'));
afterEach(() => {
  delete (globalThis as { expo?: unknown }).expo;
});
function loadRuntime(withNative: boolean) {
  jest.resetModules();
  const nativeMock = withNative ? makeNativeMock() : null;
  if (nativeMock) {
    (globalThis as { expo?: unknown }).expo = { modules: { MightyLiveProgress: nativeMock.mod } };
  } else {
    delete (globalThis as { expo?: unknown }).expo;
  }
  const store = jest.requireMock('expo-secure-store') as { items: Map<string, string> };
  store.items.clear();
  const notifeeMock = (
    jest.requireMock('react-native-notify-kit') as {
      default: {
        createChannel: jest.Mock;
        displayNotification: jest.Mock;
        cancelNotification: jest.Mock;
      };
    }
  ).default;
  notifeeMock.createChannel.mockClear();
  notifeeMock.displayNotification.mockClear();
  notifeeMock.cancelNotification.mockClear();

  const lease = (
    jest.requireMock('@/lib/push/host-lease') as {
      fake: {
        state: {
          hosts: Array<{ id: string; relayUrl: string }>;
          tokens: Record<string, string>;
          clientIds: Record<string, string>;
          clientId: string;
        };
        clients: Record<string, unknown>;
      };
    }
  ).fake;
  lease.state.hosts = [{ id: 'pair-a', relayUrl: 'wss://relay.example' }];
  lease.state.tokens = { 'pair-a': seal.deviceToken };
  lease.state.clientId = seal.clientId;
  store.items.set(
    `${PUSH_HANDLE_PREFIX}pair-a`,
    JSON.stringify({ handle: seal.handle, secret: 's'.repeat(43), relayUrl: 'wss://relay.example', fcmToken: 't' }),
  );
  (require('@/lib/i18n') as typeof import('@/lib/i18n')).resetLanguage('ko');
  const runtime = require('@/lib/push/runtime') as typeof import('@/lib/push/runtime');
  const settings = require('@/lib/push/live-progress-settings') as typeof import('@/lib/push/live-progress-settings');
  return { runtime, settings, notifeeMock, nativeMock };
}

function session(status: 'running' | 'completed', updatedAt = '2026-12-02T03:00:00Z'): MobileSessionSummary {
  return {
    id: 'pane-1',
    workspaceId: 'ws-1',
    title: 'Claude 1',
    kind: 'claude',
    provider: 'claude',
    model: 'opus',
    status: status as MobileSessionSummary['status'],
    revision: 1,
    updatedAt,
    pendingPermissions: 0,
    pendingQuestions: 0,
    queued: 0,
    terminal: false,
  };
}

it('keeps a result card the live sync still thinks is running (completed push first, foreground)', async () => {
  const { runtime, notifeeMock, nativeMock } = loadRuntime(true);
  const sync = createLiveProgressSync({
    show: (spec) => runtime.displayLiveProgress(spec),
    cancel: (id, tag) => runtime.cancelLiveProgress(id, tag),
    settledAt: (id) => runtime.liveCardSettledAt(id),
    release: (id) => runtime.releaseSettledLiveCard(id),
  });
  const snap = (status: 'running' | 'completed'): LiveSyncSnapshot => ({
    hosts: [{ id: 'pair-a', name: 'Mac' }],
    states: {
      'pair-a': {
        protocol: 1,
        revision: 1,
        hostName: 'Mac',
        workspaces: [{ id: 'ws-1', name: 'demo', path: '/demo' }],
        sessions: [session(status)],
      } as MobileState,
    },
    details: {},
    loopsByHost: {},
    viewing: null,
    enabled: true,
    isWorkspaceMuted: () => false,
  });
  runtime.setLiveSyncHosts(['pair-a']);
  await sync.reconcile(snap('running'));
  const done = sealMessage({
    v: 1,
    id: 'run:pane-1:1:completed',
    kind: 'completed',
    hostId: 'host-1',
    hostName: 'Mac',
    workspace: 'demo',
    title: 'Claude 1',
    summary: 'All tests green',
    sessionId: 'pane-1',
    at: '2026-12-02T03:02:00Z',
  });
  await runtime.showPush({ data: { v: '1', h: seal.handle, p: done } });
  await sync.reconcile(snap('completed'));
  const slot = liveSlotId('pair-a', 'pane-1');
  const ops = [
    ...nativeMock!.shown.map((s) => `show ${s.id} ${s.phase}`),
    ...nativeMock!.cancelled.map((c) => `cancel ${c.id}`),
  ];
  const resultVisible =
    notifeeMock.displayNotification.mock.calls.length > 0 || !nativeMock!.cancelled.some((c) => c.id === slot);
  expect(resultVisible).toBe(true);
});

it('closes a later run on its stopped although an earlier run of the session settled', async () => {
  const { runtime, nativeMock } = loadRuntime(true);
  const sync = createLiveProgressSync({
    show: (spec) => runtime.displayLiveProgress(spec),
    cancel: (id, tag) => runtime.cancelLiveProgress(id, tag),
    settledAt: (id) => runtime.liveCardSettledAt(id),
    release: (id) => runtime.releaseSettledLiveCard(id),
  });
  const base = { v: 1, hostId: 'host-1', hostName: 'Mac', workspace: 'demo', title: 'Claude 1', sessionId: 'pane-1' };
  // Run 1, app in the background: a progress card, then the completed result card.
  await runtime.showPush({ data: { v: '1', h: seal.handle, p: sealMessage({ ...base, id: 'progress:pane-1:e.1:1', kind: 'progress', summary: '', progress: { percent: 40, phase: 'working', seq: 1_000 }, at: '2026-12-02T03:00:00Z' }, 0x11) } });
  await runtime.showPush({ data: { v: '1', h: seal.handle, p: sealMessage({ ...base, id: 'run:pane-1:1:completed', kind: 'completed', summary: 'done', at: '2026-12-02T03:01:00Z' }, 0x12) } });
  // The app comes to the foreground; run 2 starts and the live sync draws its card.
  runtime.setLiveSyncHosts(['pair-a']);
  await sync.reconcile({
    hosts: [{ id: 'pair-a', name: 'Mac' }],
    states: { 'pair-a': { protocol: 1, revision: 2, hostName: 'Mac', workspaces: [{ id: 'ws-1', name: 'demo', path: '/demo' }], sessions: [session('running', '2026-12-02T03:04:00Z')] } as MobileState },
    details: {},
    loopsByHost: {},
    viewing: null,
    enabled: true,
    isWorkspaceMuted: () => false,
  });
  // The app goes to the background (push-root: setLiveSyncHosts([])); the user stops run 2 on the Mac: only `stopped` goes out.
  runtime.setLiveSyncHosts([]);
  await runtime.showPush({ data: { v: '1', h: seal.handle, p: sealMessage({ ...base, id: 'progress:pane-1:e.2:2:stopped', kind: 'progress', summary: '', progress: { percent: 50, phase: 'stopped', seq: 3_000 }, at: '2026-12-02T03:05:00Z' }, 0x13) } });
  const ops = [
    ...nativeMock!.shown.map((s, i) => `show#${i} ${s.phase} ongoing=${s.ongoing}`),
    ...nativeMock!.cancelled.map((c) => `cancel ${c.id}`),
  ];
  expect(nativeMock!.cancelled.map((c) => c.id)).toContain(liveSlotId('pair-a', 'pane-1'));
});

it('keeps tool activity text and secrets out of a live sync card', () => {
  const detail = {
    protocol: 1,
    revision: 1,
    session: session('running'),
    entries: [
      { id: 'u', kind: 'user', text: 'deploy', timestamp: '2026-12-02T03:00:00Z' },
      {
        id: 'a',
        kind: 'tool',
        text: '',
        timestamp: '2026-12-02T03:00:01Z',
        activity: {
          id: 'act',
          kind: 'tool',
          state: 'running',
          toolName: 'Bash',
          summary: 'curl -H "Authorization: Bearer sk-live-abcdef0123456789abcdef" https://api.example.com',
        },
      },
    ],
    permissions: [],
    queued: [],
  } as unknown as MobileSessionDetail;
  const spec = buildLiveProgressFromSession(
    'pair-a',
    { hostName: 'Mac', workspaces: [{ id: 'ws-1', name: 'demo', path: '/demo' }] },
    session('running'),
    detail,
  );
  expect(spec?.contentLine ?? '').not.toContain('sk-live-');
});
