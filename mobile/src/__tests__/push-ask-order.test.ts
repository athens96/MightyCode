/** MC-571: a question on its task's card (Android) is not lost to what else its computer sends. */
import { readFileSync } from 'node:fs';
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
    getDisplayedNotifications: jest.fn(async () => []),
    requestPermission: jest.fn(async () => ({ authorizationStatus: 1 })),
  },
  AndroidImportance: { DEFAULT: 3, HIGH: 4 },
  AndroidVisibility: { PRIVATE: 0, PUBLIC: 1, SECRET: -1 },
  EventType: { DISMISSED: 0, PRESS: 1, ACTION_PRESS: 2 },
}));
jest.mock('react-native', () => ({
  Platform: { OS: 'android', Version: 34 },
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
    state: { hosts: [] as Array<{ id: string; relayUrl: string }>, tokens: {} as Record<string, string>, clientIds: {}, clientId: '' },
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
import { PUSH_HANDLE_PREFIX } from '@/lib/push/registry';
import { PUSH_INFO, PUSH_VERSION, pushKey } from '@/lib/push/seal';

type Runtime = typeof import('@/lib/push/runtime');

const { seal } = JSON.parse(readFileSync(resolve(__dirname, '../../../native/contracts/fixtures/push.json'), 'utf8')) as {
  seal: {
    deviceToken: string;
    clientId: string;
    handle: string;
    plaintext: string;
    envelope: string;
    tampered: string[];
    otherHandle: string;
  };
};
// A plain stub before any module reset, so expo's lazy `fetch` global is never built here.
(globalThis as { fetch?: unknown }).fetch = jest.fn();
const SECRET = 's'.repeat(43);
const RELAY = 'wss://relay.example';

function sealFixtureMessage(
  overrides: Record<string, unknown> = {},
  options: { handle?: string; nonceByte?: number } = {},
): string {
  const handle = options.handle ?? seal.handle;
  const nonce = new Uint8Array(12).fill(options.nonceByte ?? 0x42);
  const key = pushKey(seal.deviceToken, seal.clientId);
  const baseMessage = JSON.parse(seal.plaintext) as Record<string, unknown>;
  const merged: Record<string, unknown> = { ...baseMessage, ...overrides };
  if ('permission' in overrides && overrides['permission'] === undefined) {
    delete merged['permission'];
  }
  const plaintext = utf8Encode(JSON.stringify(merged));
  const ciphertext = chacha20poly1305(key, nonce, utf8Encode(`${PUSH_INFO}:${handle}`)).encrypt(plaintext);
  const out = new Uint8Array(1 + nonce.length + ciphertext.length);
  out[0] = PUSH_VERSION;
  out.set(nonce, 1);
  out.set(ciphertext, 1 + nonce.length);
  return toBase64Url(out);
}

function mocks() {
  return {
    notifee: (
      jest.requireMock('react-native-notify-kit') as {
        default: {
          displayNotification: jest.Mock;
          cancelNotification: jest.Mock;
          getDisplayedNotifications: jest.Mock;
          createChannel: jest.Mock;
          requestPermission: jest.Mock;
        };
      }
    ).default,
    messaging: jest.requireMock('@react-native-firebase/messaging') as Record<string, jest.Mock>,
    store: jest.requireMock('expo-secure-store') as { items: Map<string, string> },
    lease: (jest.requireMock('@/lib/push/host-lease') as { fake: { state: Record<string, unknown> & { hosts: unknown[]; tokens: Record<string, string> }; clients: Record<string, unknown> } }).fake,
    lock: (jest.requireMock('@/lib/push/device-lock') as { isDeviceLocked: jest.Mock }).isDeviceLocked,
    permissions: (jest.requireMock('react-native') as { PermissionsAndroid: { request: jest.Mock } }).PermissionsAndroid.request,
    platform: (jest.requireMock('react-native') as { Platform: { OS: string; Version: number | string } }).Platform,
  };
}

/** Each test gets fresh module state (token, opener, retries) and a fresh keychain. */
function load(os: 'android' | 'ios' = 'android'): { runtime: Runtime; m: ReturnType<typeof mocks> } {
  jest.resetModules();
  const m = mocks();
  m.platform.OS = os;
  m.platform.Version = os === 'android' ? 34 : '18.0';
  m.store.items.clear();
  for (const fn of [
    m.notifee.displayNotification,
    m.notifee.cancelNotification,
    m.notifee.createChannel,
    m.notifee.requestPermission,
    ...Object.values(m.messaging),
    m.permissions,
  ]) {
    fn.mockClear();
  }
  m.lock.mockReturnValue(false);
  m.lease.state.hosts = [];
  m.lease.state.tokens = {};
  m.lease.state['clientId'] = seal.clientId;
  m.lease.clients = {};
  (require('@/lib/i18n') as typeof import('@/lib/i18n')).resetLanguage('ko');
  return { runtime: require('@/lib/push/runtime') as Runtime, m };
}



/** Pairing `id` holds the fixture's handle when `withHandle`, and the fixture's device token. */
function pair(m: ReturnType<typeof mocks>, id: string, withHandle: boolean, handle = seal.handle) {
  m.lease.state.hosts.push({ id, relayUrl: RELAY });
  m.lease.state.tokens[id] = seal.deviceToken;
  if (withHandle) {
    m.store.items.set(PUSH_HANDLE_PREFIX + id, JSON.stringify({ handle, secret: SECRET, relayUrl: RELAY, fcmToken: 'fcm-token-1' }));
  }
}


/** Stand-in for the Android card module: one card per (tag,id), with LiveCardNotifier.post's "kept question" rule. */
function fakeCards() {
  const cards = new Map<string, any>();
  (globalThis as any).expo = { modules: { MightyLiveProgress: {
    isSupported: () => true, supportsPromotedLiveUpdates: () => false, ensureChannel: () => true,
    showProgress: (p: any) => show(p),
    showOutcome: () => true,
    askingCards: () => [...cards.values()].filter((c) => c.phase === 'waiting' && c.target.requestId)
      .map((c) => ({ id: c.id, tag: c.tag, ...c.target })),
    cancel: (id: string) => cards.delete(id), cancelAll: () => {
      for (const [id, c] of cards) if (!(c.phase === 'waiting' && c.target.requestId)) cards.delete(id);
      return true;
    },
    setCardLayout: () => true,
  } } };
  function show(p: any) {
    const prev = cards.get(p.id);
    if (prev && p.phase === 'waiting' && !p.target.requestId && prev.phase === 'waiting' && prev.target.requestId) return true;
    cards.set(p.id, p); return true;
  }
  return cards;
}
const describeCards = (cards: Map<string, any>) => [...cards.values()].map((c) =>
  ({ phase: c.phase, requestId: c.target.requestId ?? null, actions: c.actions.map((a: any) => a.id) }));
const at = (second: number) => `2026-12-29T10:00:${String(second).padStart(2, '0')}.000Z`;
const push = (o: Record<string, unknown>) => ({ data: { v: '1', h: seal.handle, p: sealFixtureMessage(o) } });
const progress = (seq: number, phase: string) => push({ at: at(seq), id: `progress:pane-1:${seq}`, kind: 'progress', permission: undefined,
  summary: '', progress: { percent: 40, phase, seq, step: 2, total: 5 } });
const perm = (id: string, second = 2) => push({ at: at(second), id: `request:run-1:${id}`, kind: 'permission', summary: `cmd ${id}`,
  permission: { requestId: id, runId: 'run-1', buttons: 'claude' } });
const notes = (m: ReturnType<typeof mocks>) => m.notifee.displayNotification.mock.calls.map((c) => c[0].id.split(':').slice(1).join(':'));

const asks = (cards: Map<string, any>) => [...cards.values()].map((c) => c.target.requestId ?? '');

it('keeps the first of two requests on the card, and tells the second by itself', async () => {
  const cards = fakeCards();
  const { runtime, m } = load();
  pair(m, 'pair-b', true);
  await runtime.showPush(progress(1, 'working'));
  await runtime.showPush(perm('q1'));
  await runtime.showPush(perm('q2', 3));
  expect(asks(cards)).toEqual(['q1']);
  expect(notes(m)).toEqual(['request:run-1:q2']);
});

it('ignores what the computer said before the question, and follows what it says after', async () => {
  const cards = fakeCards();
  const { runtime, m } = load();
  pair(m, 'pair-b', true);
  await runtime.showPush(perm('q1', 5));
  await runtime.showPush(progress(1, 'working'));
  await runtime.showPush(progress(4, 'stopped'));
  expect(asks(cards)).toEqual(['q1']);
  await runtime.showPush(push({ at: at(3), id: 'run:run-0:completed', kind: 'completed', permission: undefined, summary: 'done' }));
  expect(asks(cards)).toEqual(['q1']);
  expect(notes(m)).toHaveLength(1);
  await runtime.showPush(progress(6, 'working'));
  expect(describeCards(cards)).toEqual([expect.objectContaining({ phase: 'working' })]);
});

it('keeps a card that asks when live cards are switched off', async () => {
  const cards = fakeCards();
  const { runtime, m } = load();
  pair(m, 'pair-b', true);
  await runtime.showPush(perm('q1'));
  runtime.clearAllLiveProgress();
  expect(asks(cards)).toEqual(['q1']);
  expect(runtime.isAskingCard([...cards.keys()][0]!)).toBe(true);
});
