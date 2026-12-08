import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

// MC-286: the iPhone's live card is a Live Activity, and its permission alerts carry 허용/거절 through a category.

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
    setNotificationCategories: jest.fn(async () => undefined),
  },
  AndroidImportance: { DEFAULT: 3, HIGH: 4 },
  AndroidVisibility: { PRIVATE: 0, PUBLIC: 1, SECRET: -1 },
  EventType: { DISMISSED: 0, PRESS: 1, ACTION_PRESS: 2 },
}));
jest.mock('react-native', () => ({
  Platform: { OS: 'ios', Version: '18.0' },
  PermissionsAndroid: { request: jest.fn(async () => 'granted'), PERMISSIONS: { POST_NOTIFICATIONS: 'post' } },
  AppState: { currentState: 'background', addEventListener: jest.fn(() => ({ remove: jest.fn() })) },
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
jest.mock('expo-file-system', () => ({ File: class {}, Paths: { document: 'document' } }));
// What device-lock.ts answers on an iPhone in the background, where iOS runs a button only after the unlock.
jest.mock('@/lib/push/device-lock', () => ({ isDeviceLocked: jest.fn(() => true) }));
jest.mock('@/lib/push/workspace-mute', () => ({ workspaceMute: { shouldShow: jest.fn(async () => true) } }));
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
import type { LiveProgressSpec } from '@/lib/push/live-progress';
import { PUSH_HANDLE_PREFIX } from '@/lib/push/registry';
import { PUSH_INFO, PUSH_VERSION, pushKey } from '@/lib/push/seal';

type Runtime = typeof import('@/lib/push/runtime');
type LiveActivity = typeof import('@/lib/push/live-activity');
type LiveProgress = typeof import('@/lib/push/live-progress');

const { seal } = JSON.parse(readFileSync(resolve(__dirname, '../../../native/contracts/fixtures/push.json'), 'utf8')) as {
  seal: { deviceToken: string; clientId: string; handle: string; plaintext: string };
};
(globalThis as { fetch?: unknown }).fetch = jest.fn();

function sealed(overrides: Record<string, unknown>, nonceByte = 0x42): string {
  const nonce = new Uint8Array(12).fill(nonceByte);
  const merged: Record<string, unknown> = { ...(JSON.parse(seal.plaintext) as Record<string, unknown>), ...overrides };
  if ('permission' in overrides && overrides['permission'] === undefined) delete merged['permission'];
  const ciphertext = chacha20poly1305(pushKey(seal.deviceToken, seal.clientId), nonce, utf8Encode(`${PUSH_INFO}:${seal.handle}`)).encrypt(
    utf8Encode(JSON.stringify(merged)),
  );
  const out = new Uint8Array(1 + nonce.length + ciphertext.length);
  out[0] = PUSH_VERSION;
  out.set(nonce, 1);
  out.set(ciphertext, 1 + nonce.length);
  return toBase64Url(out);
}

/** The iOS module, as the app sees it on a phone that allows Live Activities. */
function fakeModule(supported = true) {
  return {
    isLiveActivitySupported: jest.fn(() => supported),
    startOrUpdateActivity: jest.fn(async (_id: string, _state: unknown, _staleAfterSec: number) => true),
    endActivity: jest.fn(async (_id: string, _state: unknown, _dismissAfterSec: number) => true),
    endAll: jest.fn(async () => true),
  };
}

type NotifeeMock = Record<'createChannel' | 'displayNotification' | 'cancelNotification' | 'requestPermission' | 'setNotificationCategories', jest.Mock>;
const notifee = () => (jest.requireMock('react-native-notify-kit') as { default: NotifeeMock }).default;
const platform = () => (jest.requireMock('react-native') as { Platform: { OS: string } }).Platform;

function load(os: 'ios' | 'android' = 'ios', native: ReturnType<typeof fakeModule> | null = fakeModule()) {
  jest.resetModules();
  platform().OS = os;
  (globalThis as { expo?: unknown }).expo = native ? { modules: { MightyLiveProgress: native } } : undefined;
  for (const fn of Object.values(notifee())) fn.mockClear();
  const store = jest.requireMock('expo-secure-store') as { items: Map<string, string> };
  store.items.clear();
  const lease = (jest.requireMock('@/lib/push/host-lease') as { fake: { state: Record<string, unknown> & { hosts: unknown[]; tokens: Record<string, string> }; clients: Record<string, unknown> } }).fake;
  lease.state.hosts = [{ id: 'pair-b', relayUrl: 'wss://relay.example' }];
  lease.state.tokens = { 'pair-b': seal.deviceToken };
  lease.state['clientId'] = seal.clientId;
  lease.clients = {};
  store.items.set(PUSH_HANDLE_PREFIX + 'pair-b', JSON.stringify({ handle: seal.handle, secret: 's'.repeat(43), relayUrl: 'wss://relay.example', fcmToken: 'fcm-token-1' }));
  (require('@/lib/i18n') as typeof import('@/lib/i18n')).resetLanguage('ko');
  return {
    runtime: require('@/lib/push/runtime') as Runtime,
    activity: require('@/lib/push/live-activity') as LiveActivity,
    live: require('@/lib/push/live-progress') as LiveProgress,
    native,
    lease,
  };
}

afterAll(() => {
  delete (globalThis as { expo?: unknown }).expo;
});

const t = (key: string): string => (require('@/lib/i18n') as typeof import('@/lib/i18n')).t(key);

function progressPush(live: LiveProgress, progress: Record<string, unknown>, title = '로그인 화면 다크 모드 고치기'): LiveProgressSpec {
  return live.buildLiveProgressSpec(
    {
      v: 1,
      id: 'progress:pane-1:1:1',
      kind: 'progress',
      hostId: 'host-1',
      hostName: 'MacBook Pro',
      workspace: 'demo',
      title,
      summary: 'theme.css 색 변수를 나누는 중',
      sessionId: 'pane-1',
      progress: { percent: 40, phase: 'working', ...progress },
      at: '2026-12-08T00:00:00Z',
    } as never,
    'pair-b',
  );
}

describe('liveActivityStateFor', () => {
  it('turns a planned run into n/m, one cell per step and the card link', () => {
    const { activity, live } = load();
    const spec = progressPush(live, { step: 3, total: 7, startedAtMs: 1_000 });
    const state = activity.liveActivityStateFor(spec);
    expect(state).toEqual(
      expect.objectContaining({
        title: '로그인 화면 다크 모드 고치기',
        hostName: 'MacBook Pro · demo',
        stepIndex: 3,
        stepTotal: 7,
        phase: 'working',
        segments: 'ddcpppp',
        startedAtMs: 1_000,
        waiting: false,
        deepLink: 'mightycode://host/pair-b/session/pane-1',
      }),
    );
    expect(state.resultLine).toBeUndefined();
  });

  it('marks the failed step, fills a completed plan and carries the result line', () => {
    const { activity, live } = load();
    const failed = activity.liveActivityStateFor(progressPush(live, { phase: 'failed', step: 5, total: 7 }));
    expect(failed.segments).toBe('ddddfpp');
    expect(failed.resultLine).toBe('theme.css 색 변수를 나누는 중');
    const done = activity.liveActivityStateFor(progressPush(live, { phase: 'completed', step: 7, total: 7 }));
    expect(done.segments).toBe('ddddddd');
    expect(done.percent).toBe(100);
  });

  it('draws a plain bar for a run without a plan or with a very long one', () => {
    const { activity, live } = load();
    const plainSpec = progressPush(live, {});
    const plain = activity.liveActivityStateFor(plainSpec);
    expect(plain).toEqual(expect.objectContaining({ stepIndex: 0, stepTotal: 0, segments: '', stepTitle: plainSpec.stepTitle }));
    const long = activity.liveActivityStateFor(progressPush(live, { step: 2, total: activity.MAX_ACTIVITY_SEGMENTS + 1 }));
    expect(long.segments).toBe('');
    expect(long.stepTotal).toBe(activity.MAX_ACTIVITY_SEGMENTS + 1);
  });

  it('reads the step names and the question when the card has them', () => {
    const { activity, live } = load();
    const spec = {
      ...progressPush(live, { phase: 'waiting', step: 4, total: 7 }),
      question: '명령 실행: npm test',
      stepTitle: '스타일 고치기',
      stepRows: [
        { label: '원인 찾기', state: 'done' },
        { label: '스타일 고치기', state: 'current' },
        { label: '테스트 추가', state: 'pending' },
      ],
    } as LiveProgressSpec;
    const state = activity.liveActivityStateFor(spec);
    expect(state).toEqual(
      expect.objectContaining({ stepTitle: '스타일 고치기', nextTitle: '테스트 추가', contentLine: '명령 실행: npm test', waiting: true }),
    );
  });
});

describe('showLiveActivity', () => {
  it('starts or updates a running card, stale after its timeout', async () => {
    const { activity, live, native } = load();
    const spec = progressPush(live, { step: 3, total: 7, timeoutMs: 120_000 });
    expect(await activity.showLiveActivity(spec)).toBe(true);
    expect(native!.startOrUpdateActivity).toHaveBeenCalledWith(spec.id, activity.liveActivityStateFor(spec), 120);
  });

  it('ends a result after a few minutes and a stopped run at once', async () => {
    const { activity, live, native } = load();
    const done = progressPush(live, { phase: 'completed' });
    await activity.showLiveActivity(done);
    expect(native!.endActivity).toHaveBeenCalledWith(done.id, activity.liveActivityStateFor(done), activity.LIVE_ACTIVITY_RESULT_DISMISS_SEC);
    await activity.showLiveActivity(progressPush(live, { phase: 'stopped' }));
    expect(native!.endActivity).toHaveBeenLastCalledWith(done.id, null, 0);
    expect(native!.startOrUpdateActivity).not.toHaveBeenCalled();
  });

  it('does nothing on Android or without the module', async () => {
    const android = load('android');
    expect(android.activity.isLiveActivitySupported()).toBe(false);
    expect(await android.activity.showLiveActivity(progressPush(android.live, {}))).toBe(false);
    expect(android.native!.startOrUpdateActivity).not.toHaveBeenCalled();
    const bare = load('ios', null);
    expect(bare.activity.isLiveActivitySupported()).toBe(false);
    expect(await bare.activity.showLiveActivity(progressPush(bare.live, {}))).toBe(false);
  });
});

describe('the iPhone runtime', () => {
  const progress = (seq: number, phase = 'working') =>
    sealed({ kind: 'progress', permission: undefined, id: `progress:pane-1:x.1:${seq}`, progress: { percent: 40, phase, seq, step: 2, total: 5 } }, seq);

  it('asks for progress only when Live Activities are allowed and the switch is on', async () => {
    expect(load('ios').runtime.registerKinds()).toContain('progress');
    expect(load('ios', fakeModule(false)).runtime.registerKinds()).not.toContain('progress');
    const off = load('ios');
    const settings = require('@/lib/push/live-progress-settings') as typeof import('@/lib/push/live-progress-settings');
    await settings.liveProgressSettings.setEnabled(false);
    expect(off.runtime.registerKinds()).not.toContain('progress');
  });

  it('draws a progress push as a Live Activity, never as a notification, and ends it for a stopped run', async () => {
    const { runtime, native } = load();
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: progress(1) } });
    expect(native!.startOrUpdateActivity).toHaveBeenCalledTimes(1);
    expect(native!.startOrUpdateActivity.mock.calls[0]![0]).toBe('live:pair-b:pane-1');
    expect(notifee().displayNotification).not.toHaveBeenCalled();
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: progress(2, 'stopped') } });
    expect(native!.endActivity).toHaveBeenCalledWith('live:pair-b:pane-1', null, 0);
  });

  it('shows the result on the Live Activity and still sounds the alert', async () => {
    const { runtime, native } = load();
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: progress(1) } });
    await runtime.showPush({
      data: { v: '1', h: seal.handle, p: sealed({ kind: 'completed', permission: undefined, id: 'completed:pane-1:1', summary: '테스트 3개 추가' }, 9) },
    });
    const [id, state, dismissAfter] = native!.endActivity.mock.calls[0]!;
    expect(id).toBe('live:pair-b:pane-1');
    expect(state).toEqual(expect.objectContaining({ phase: 'completed', resultLine: '테스트 3개 추가' }));
    expect(dismissAfter).toBeGreaterThan(0);
    expect(runtime.liveCardSettledAt('live:pair-b:pane-1')).toBeDefined();
    expect(notifee().displayNotification).toHaveBeenCalledTimes(1);
  });

  it('gives a permission alert its button category, registered with unlock required', async () => {
    const { runtime } = load();
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: sealed({}) } });
    const shown = notifee().displayNotification.mock.calls[0]![0];
    expect(shown.ios).toEqual({ categoryId: 'permission-claude' });
    const categories = notifee().setNotificationCategories.mock.calls[0]![0] as Array<{ id: string; actions: Array<Record<string, unknown>> }>;
    expect(categories.map((category) => category.id)).toEqual(['permission-claude', 'permission-antigravity', 'permission-antigravityOnce']);
    expect(categories[0]!.actions).toEqual([
      { id: 'allow', title: t('permission.allow'), authenticationRequired: true, destructive: false, foreground: false },
      { id: 'deny', title: t('permission.deny'), authenticationRequired: true, destructive: true, foreground: false },
    ]);
  });

  it('answers a button from the background (iOS asked to unlock first) and drops the buttons quietly', async () => {
    const { runtime, lease } = load();
    const respondPermission = jest.fn(async () => ({ ok: true }));
    lease.clients['pair-b'] = { respondPermission };
    const notification = {
      id: 'n-1',
      title: 'title',
      body: 'body',
      data: { storageId: 'pair-b', sessionId: 'pane-1', kind: 'permission', requestId: 'req-1', runId: 'run-1', buttons: 'claude' },
      ios: { categoryId: 'permission-claude' },
    };
    await runtime.handleNotificationEvent({ type: 2, detail: { notification, pressAction: { id: 'deny' } } } as never);
    expect(respondPermission).toHaveBeenCalledWith('pane-1', { requestId: 'req-1', runId: 'run-1', allow: false }, expect.any(AbortSignal));
    const update = notifee().displayNotification.mock.calls[0]![0];
    expect(update.body).toBe(t('phone.push.outcome.denied'));
    expect(update.ios).toEqual({ interruptionLevel: 'passive' });
  });

  it('ends every Live Activity when the switch goes off', () => {
    const { runtime, native } = load();
    runtime.clearAllLiveProgress();
    expect(native!.endAll).toHaveBeenCalledTimes(1);
  });
});
