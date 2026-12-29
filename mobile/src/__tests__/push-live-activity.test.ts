import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

// MC-286: the iPhone's live card is a Live Activity, and its permission alerts carry 허용/거절 through a category.
// MC-307: one Live Activity for the phone holds every task (a card for one, a dashboard for several) and answers in place.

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
  const listeners: Array<(event: Record<string, unknown>) => void> = [];
  const tokenListeners: Array<(event: Record<string, unknown>) => void> = [];
  return {
    listeners,
    tokenListeners,
    startTokenDelivery: jest.fn(),
    setRemoteConfig: jest.fn((_json: string) => true),
    isLiveActivitySupported: jest.fn(() => supported),
    startOrUpdateActivity: jest.fn(async (_id: string, _state: string, _staleAfterSec: number) => true),
    endActivity: jest.fn(async (_id: string, _state: string | null, _dismissAfterSec: number) => true),
    endAll: jest.fn(async () => true),
    currentState: jest.fn((_id: string): string | null => null),
    startActionDelivery: jest.fn(),
    finishAction: jest.fn((_token: string) => undefined),
    addListener: jest.fn((event: string, listener: (event: Record<string, unknown>) => void) => {
      (event === 'onLiveToken' ? tokenListeners : listeners).push(listener);
      return { remove: jest.fn() };
    }),
  };
}

type ActivityState = import('@/lib/push/live-activity').LiveActivityState;

/** The state the module was last given to show (started, updated or ended with). */
function lastState(native: ReturnType<typeof fakeModule>): ActivityState {
  const calls = [
    ...native.startOrUpdateActivity.mock.invocationCallOrder.map((order, i) => [order, native.startOrUpdateActivity.mock.calls[i]![1]] as const),
    ...native.endActivity.mock.invocationCallOrder.map((order, i) => [order, native.endActivity.mock.calls[i]![1]] as const),
  ].sort((a, b) => a[0] - b[0]);
  const json = calls[calls.length - 1]?.[1];
  if (typeof json !== 'string') throw new Error('no state shown');
  return JSON.parse(json) as ActivityState;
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
    actions: require('@/lib/push/live-actions') as typeof import('@/lib/push/live-actions'),
    live: require('@/lib/push/live-progress') as LiveProgress,
    native,
    lease,
  };
}

afterAll(() => {
  delete (globalThis as { expo?: unknown }).expo;
});

const t = (key: string): string => (require('@/lib/i18n') as typeof import('@/lib/i18n')).t(key);

function progressPush(
  live: LiveProgress,
  progress: Record<string, unknown>,
  title = '로그인 화면 다크 모드 고치기',
  sessionId = 'pane-1',
): LiveProgressSpec {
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
      sessionId,
      progress: { percent: 40, phase: 'working', ...progress },
      at: '2026-12-08T00:00:00Z',
    } as never,
    'pair-b',
  );
}

describe('liveActivityTaskFor', () => {
  it('turns a planned run into n/m, one cell per step and the card link', () => {
    const { activity, live } = load();
    const spec = progressPush(live, { step: 3, total: 7, startedAtMs: 1_000 });
    const state = activity.liveActivityTaskFor(spec);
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
    const failed = activity.liveActivityTaskFor(progressPush(live, { phase: 'failed', step: 5, total: 7 }));
    expect(failed.segments).toBe('ddddfpp');
    expect(failed.resultLine).toBe('theme.css 색 변수를 나누는 중');
    const done = activity.liveActivityTaskFor(progressPush(live, { phase: 'completed', step: 7, total: 7 }));
    expect(done.segments).toBe('ddddddd');
    expect(done.percent).toBe(100);
  });

  it('draws a plain bar for a run without a plan or with a very long one', () => {
    const { activity, live } = load();
    const plainSpec = progressPush(live, {});
    const plain = activity.liveActivityTaskFor(plainSpec);
    expect(plain).toEqual(expect.objectContaining({ stepIndex: 0, stepTotal: 0, segments: '', stepTitle: plainSpec.stepTitle }));
    const long = activity.liveActivityTaskFor(progressPush(live, { step: 2, total: activity.MAX_ACTIVITY_SEGMENTS + 1 }));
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
    const state = activity.liveActivityTaskFor(spec);
    expect(state).toEqual(
      expect.objectContaining({ stepTitle: '스타일 고치기', nextTitle: '테스트 추가', contentLine: '명령 실행: npm test', waiting: true }),
    );
  });
});

describe('liveActivityTaskFor (MC-307)', () => {
  it('gives a running task its step list and a waiting one its answers', () => {
    const { activity, live } = load();
    const running = {
      ...progressPush(live, { step: 2, total: 7 }),
      stepRows: [
        { label: '원인 확인', state: 'done' },
        { label: '스타일 고치기', state: 'current' },
        { label: '테스트 실행', state: 'pending' },
        { label: '맥 빌드', state: 'pending' },
      ],
      stepRowsMore: 2,
    } as LiveProgressSpec;
    expect(activity.liveActivityTaskFor(running)).toEqual(
      expect.objectContaining({
        rows: [
          { label: '원인 확인', state: 'd' },
          { label: '스타일 고치기', state: 'c' },
          { label: '테스트 실행', state: 'p' },
          { label: '맥 빌드', state: 'p' },
        ],
        rowsMore: '+2단계 더',
      }),
    );
    const waiting = {
      ...progressPush(live, { phase: 'waiting' }),
      actions: [
        { id: 'allow', title: '허용' },
        { id: 'deny', title: '거절' },
        { id: 'open', title: '열기' },
      ],
      target: { storageId: 'pair-b', sessionId: 'pane-1', requestId: 'req-1', runId: 'run-1', buttons: 'claude' },
    } as LiveProgressSpec;
    const task = activity.liveActivityTaskFor(waiting);
    expect(task.actions).toEqual([
      { id: 'allow', title: '허용' },
      { id: 'deny', title: '거절' },
    ]);
    expect(task.target).toEqual(waiting.target);
    expect(task.rows).toBeUndefined();
  });

  it('leaves the answers out when there is no request to answer', () => {
    const { activity, live } = load();
    const waiting = {
      ...progressPush(live, { phase: 'waiting' }),
      actions: [{ id: 'allow', title: '허용' }],
      target: { storageId: 'pair-b', sessionId: 'pane-1' },
    } as LiveProgressSpec;
    expect(activity.liveActivityTaskFor(waiting).actions).toBeUndefined();
  });
});

describe('showLiveActivity', () => {
  it('starts or updates the one activity, stale after the card\'s timeout', async () => {
    const { activity, live, native } = load();
    const spec = progressPush(live, { step: 3, total: 7, timeoutMs: 120_000 });
    expect(await activity.showLiveActivity(spec)).toBe(true);
    const [slot, , staleAfter] = native!.startOrUpdateActivity.mock.calls[0]!;
    expect(slot).toBe(activity.LIVE_ACTIVITY_SLOT);
    expect(staleAfter).toBe(120);
    expect(lastState(native!)).toEqual({ tasks: [activity.liveActivityTaskFor(spec)], summary: '작업 1개', more: 0, moreLine: '' });
  });

  it('ends with the result for a few minutes, and at once when the last task stopped', async () => {
    const { activity, live, native } = load();
    const done = progressPush(live, { phase: 'completed' });
    expect(await activity.showLiveActivity(done)).toBe(true);
    const [slot, json, dismissAfter] = native!.endActivity.mock.calls[0]!;
    expect([slot, dismissAfter]).toEqual([activity.LIVE_ACTIVITY_SLOT, activity.LIVE_ACTIVITY_RESULT_DISMISS_SEC]);
    expect(JSON.parse(json!).tasks).toEqual([activity.liveActivityTaskFor(done)]);
    expect(await activity.showLiveActivity(progressPush(live, { phase: 'stopped' }))).toBe(true);
    expect(native!.endActivity).toHaveBeenLastCalledWith(activity.LIVE_ACTIVITY_SLOT, null, 0);
    expect(native!.startOrUpdateActivity).not.toHaveBeenCalled();
  });

  it('puts every task on one activity: the waiting one first, three rows and how many more', async () => {
    const { activity, live, native } = load();
    await activity.showLiveActivity(progressPush(live, { step: 1, total: 3 }, '터미널 표시 고치기', 'pane-1'));
    await activity.showLiveActivity(progressPush(live, { step: 2, total: 4 }, '릴리스 노트 쓰기', 'pane-2'));
    await activity.showLiveActivity(progressPush(live, { phase: 'waiting', step: 2, total: 4 }, '테스트 고치기', 'pane-3'));
    await activity.showLiveActivity(progressPush(live, { step: 1, total: 2 }, '문서 정리', 'pane-4'));
    const state = lastState(native!);
    expect(state.tasks.map((task) => task.title)).toEqual(['테스트 고치기', '터미널 표시 고치기', '릴리스 노트 쓰기']);
    expect(state).toEqual(expect.objectContaining({ summary: '작업 4개 · 확인 필요 1', more: 1, moreLine: '+1개 더' }));
    expect(native!.startOrUpdateActivity.mock.calls.every(([slot]) => slot === activity.LIVE_ACTIVITY_SLOT)).toBe(true);
  });

  it('keeps the task in front while another one moves, and only it carries the step list', async () => {
    const { activity, live, native } = load();
    const rows = { stepRows: [{ label: '고치기', state: 'current' }], stepRowsMore: 0 };
    await activity.showLiveActivity({ ...progressPush(live, { step: 1, total: 3 }, 'A', 'pane-1'), ...rows } as LiveProgressSpec);
    await activity.showLiveActivity({ ...progressPush(live, { step: 1, total: 3 }, 'B', 'pane-2'), ...rows } as LiveProgressSpec);
    await activity.showLiveActivity({ ...progressPush(live, { step: 2, total: 3 }, 'B', 'pane-2'), ...rows } as LiveProgressSpec);
    const state = lastState(native!);
    expect(state.tasks.map((task) => task.title)).toEqual(['A', 'B']);
    expect(state.tasks[0]!.rows).toHaveLength(1);
    expect(state.tasks[1]!.rows).toBeUndefined();
  });

  it('keeps an ended task as a result row while others run, and drops it after five minutes', async () => {
    const { activity, live, native } = load();
    const now = jest.spyOn(Date, 'now');
    try {
      now.mockReturnValue(1_000_000);
      await activity.showLiveActivity(progressPush(live, { step: 1, total: 2 }, 'A', 'pane-1'));
      await activity.showLiveActivity(progressPush(live, { phase: 'completed' }, 'B', 'pane-2'));
      expect(lastState(native!).tasks.map((task) => task.phase)).toEqual(['working', 'completed']);
      now.mockReturnValue(1_000_000 + activity.LIVE_ACTIVITY_RESULT_DISMISS_SEC * 1000);
      await activity.showLiveActivity(progressPush(live, { step: 2, total: 2 }, 'A', 'pane-1'));
      expect(lastState(native!).tasks.map((task) => task.title)).toEqual(['A']);
    } finally {
      now.mockRestore();
    }
  });

  it('reads the tasks back from the activity after a relaunch', async () => {
    const { activity, live, native } = load();
    const earlier = activity.liveActivityTaskFor(progressPush(live, { step: 1, total: 3 }, '이전 작업', 'pane-9'));
    native!.currentState.mockReturnValue(JSON.stringify({ tasks: [earlier], summary: '작업 1개', more: 0, moreLine: '' }));
    await activity.showLiveActivity(progressPush(live, { step: 1, total: 2 }, '새 작업', 'pane-1'));
    expect(lastState(native!).tasks.map((task) => task.title)).toEqual(['이전 작업', '새 작업']);
    expect(native!.currentState).toHaveBeenCalledTimes(1);
  });

  it('takes one task off, and ends the activity with the last one', async () => {
    const { activity, live, native } = load();
    const a = progressPush(live, { step: 1, total: 2 }, 'A', 'pane-1');
    await activity.showLiveActivity(a);
    await activity.showLiveActivity(progressPush(live, { step: 1, total: 2 }, 'B', 'pane-2'));
    await activity.endLiveActivity(a.id);
    expect(lastState(native!).tasks.map((task) => task.title)).toEqual(['B']);
    await activity.endLiveActivity('live:pair-b:pane-2');
    expect(native!.endActivity).toHaveBeenLastCalledWith(activity.LIVE_ACTIVITY_SLOT, null, 0);
  });

  it('keeps the state under the size ActivityKit takes', () => {
    const { activity, live } = load();
    const long = '가'.repeat(80);
    const task = {
      ...activity.liveActivityTaskFor(progressPush(live, { step: 2, total: 7 }, long)),
      hostName: long,
      contentLine: long,
      nextTitle: long,
      rows: Array.from({ length: 4 }, () => ({ label: long, state: 'p' as const })),
      rowsMore: long,
    };
    const state = { tasks: [task, task, task], summary: '작업 3개', more: 0, moreLine: '' };
    const json = activity.fitActivityState(state);
    expect(Buffer.byteLength(json, 'utf8')).toBeLessThanOrEqual(activity.MAX_ACTIVITY_STATE_BYTES);
    const fitted = JSON.parse(json) as ActivityState;
    expect(fitted.tasks.length + fitted.more).toBe(3);
    expect(fitted.tasks[0]!.title).toBe(task.title);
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

describe('the Live Activity\'s answer buttons (MC-307)', () => {
  function waitingSpec(live: LiveProgress): LiveProgressSpec {
    return {
      ...progressPush(live, { phase: 'waiting', step: 2, total: 4 }),
      question: '명령 실행: npm install',
      actions: [
        { id: 'allow', title: '허용' },
        { id: 'deny', title: '거절' },
      ],
      target: { storageId: 'pair-b', sessionId: 'pane-1', requestId: 'req-1', runId: 'run-1', buttons: 'claude' },
    } as LiveProgressSpec;
  }

  const flush = async () => {
    for (let i = 0; i < 10; i += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  };

  it('answers on the pairing the task was shown for, then shows what happened without the buttons', async () => {
    const { activity, actions, live, native } = load();
    const spec = waitingSpec(live);
    await activity.showLiveActivity(spec);
    expect(lastState(native!).tasks[0]!.actions).toHaveLength(2);
    const respond = jest.fn(async () => undefined);
    await actions.runLiveActivityAction(
      { cardId: spec.id, action: 'allow', storageId: 'pair-b', sessionId: 'pane-1', requestId: 'req-1', runId: 'run-1', buttons: 'claude' },
      {
        isDeviceLocked: () => false,
        respond,
        stillPending: async () => true,
        answer: async () => 'answered' as const,
        stop: async () => undefined,
        submit: async () => undefined,
      },
    );
    expect(respond).toHaveBeenCalledWith('pair-b', 'pane-1', { requestId: 'req-1', runId: 'run-1', allow: true });
    const task = lastState(native!).tasks[0]!;
    expect(task.note).toBe(t('phone.push.outcome.allowed'));
    expect(task.actions).toBeUndefined();
  });

  it('hears a button that woke the app, and tells iOS when its work is done', async () => {
    const { activity, actions, live, native, lease } = load();
    const spec = waitingSpec(live);
    await activity.showLiveActivity(spec);
    const respondPermission = jest.fn(async () => ({ ok: true }));
    lease.clients['pair-b'] = {
      respondPermission,
      session: jest.fn(async () => ({ permissions: [{ id: 'req-1', runId: 'run-1' }] })),
    };
    actions.listenForLiveCardActions();
    expect(native!.startActionDelivery).toHaveBeenCalledTimes(1);
    native!.listeners[0]!({
      token: 'tok-1',
      cardId: spec.id,
      action: 'deny',
      storageId: 'pair-b',
      sessionId: 'pane-1',
      requestId: 'req-1',
      runId: 'run-1',
      buttons: 'claude',
    });
    await flush();
    expect(respondPermission).toHaveBeenCalledWith('pane-1', { requestId: 'req-1', runId: 'run-1', allow: false }, expect.any(AbortSignal));
    expect(native!.finishAction).toHaveBeenCalledWith('tok-1');
    expect(lastState(native!).tasks[0]!.note).toBe(t('phone.push.outcome.denied'));
  });

  it('drops the buttons when the permission notification answered the same request', async () => {
    const { activity, runtime, live, native, lease } = load();
    const spec = waitingSpec(live);
    await activity.showLiveActivity(spec);
    lease.clients['pair-b'] = { respondPermission: jest.fn(async () => ({ ok: true })) };
    const notification = {
      id: 'n-1',
      title: 'title',
      body: 'body',
      data: { storageId: 'pair-b', sessionId: 'pane-1', kind: 'permission', requestId: 'req-1', runId: 'run-1', buttons: 'claude' },
      ios: { categoryId: 'permission-claude' },
    };
    await runtime.handleNotificationEvent({ type: 2, detail: { notification, pressAction: { id: 'allow' } } } as never);
    const task = lastState(native!).tasks[0]!;
    expect(task.note).toBe(t('phone.push.outcome.allowed'));
    expect(task.actions).toBeUndefined();
  });

  it('sends a question\'s choice from the island, and counts the tasks on a board (MC-569)', async () => {
    const { activity, actions, runtime, live, native } = load();
    const spec = {
      ...waitingSpec(live),
      question: '어느 색으로 할까요?',
      actions: [{ id: 'option0', title: '파랑' }, { id: 'option1', title: '빨강' }, { id: 'open', title: '열기' }],
      target: { storageId: 'pair-b', sessionId: 'pane-1', requestId: 'req-1', runId: 'run-1' },
    } as LiveProgressSpec;
    await activity.showLiveActivity(spec);
    await activity.showLiveActivity(progressPush(live, { step: 1, total: 3 }, 'B', 'pane-2'));
    expect(lastState(native!).tasks[0]!.actions?.map((a) => a.id)).toEqual(['option0', 'option1']);
    expect((lastState(native!) as { board?: boolean }).board).toBeUndefined();
    await runtime.chooseLiveCardLayout('board');
    expect(lastState(native!)).toMatchObject({ board: true, summary: '답 필요 1 · 진행 1' });

    const answer = jest.fn(async () => 'answered' as const);
    await actions.runLiveActivityAction(
      { cardId: spec.id, action: 'option1', storageId: 'pair-b', sessionId: 'pane-1', requestId: 'req-1', runId: 'run-1' },
      { isDeviceLocked: () => false, respond: jest.fn(), stillPending: async () => true, answer, stop: jest.fn(), submit: jest.fn() },
    );
    expect(answer).toHaveBeenCalledWith('pair-b', { sessionId: 'pane-1', requestId: 'req-1', runId: 'run-1' }, { option: 1 });
    const task = lastState(native!).tasks.find((each) => each.id === spec.id)!;
    expect(task.note).toBe(t('phone.push.outcome.answered'));
    expect(task.actions).toBeUndefined();
    // The host's word that it is answered does not write over what this phone sent.
    await activity.noteLiveActivityTask(spec.id, t('phone.push.outcome.resolved'), 'resolved', 'req-1');
    expect(lastState(native!).tasks.find((each) => each.id === spec.id)!.note).toBe(t('phone.push.outcome.answered'));
  });

  it('leaves a task alone that already moved past the answered request', async () => {
    const { activity, live, native } = load();
    await activity.showLiveActivity(progressPush(live, { step: 3, total: 4 }));
    const shown = native!.startOrUpdateActivity.mock.calls.length;
    await activity.noteLiveActivityTask('live:pair-b:pane-1', t('phone.push.outcome.allowed'), 'done', 'req-1');
    expect(native!.startOrUpdateActivity.mock.calls.length).toBe(shown);
    expect(lastState(native!).tasks[0]!.note).toBeUndefined();
  });

  it('ignores anything but an answer', async () => {
    const { actions } = load();
    const respond = jest.fn(async () => undefined);
    const deps = { isDeviceLocked: () => false, respond, stillPending: async () => true, answer: async () => 'answered' as const, stop: jest.fn(), submit: jest.fn() };
    await actions.runLiveActivityAction({ cardId: 'live:pair-b:pane-1', action: 'stopConfirm', storageId: 'pair-b', sessionId: 'pane-1' }, deps);
    expect(respond).not.toHaveBeenCalled();
    expect(deps.stop).not.toHaveBeenCalled();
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
    expect(native!.startOrUpdateActivity.mock.calls[0]![0]).toBe('mighty-live');
    expect(lastState(native!).tasks[0]!.id).toBe('live:pair-b:pane-1');
    expect(notifee().displayNotification).not.toHaveBeenCalled();
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: progress(2, 'stopped') } });
    expect(native!.endActivity).toHaveBeenCalledWith('mighty-live', null, 0);
  });

  it('shows the result on the Live Activity and still sounds the alert', async () => {
    const { runtime, native } = load();
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: progress(1) } });
    await runtime.showPush({
      data: { v: '1', h: seal.handle, p: sealed({ kind: 'completed', permission: undefined, id: 'completed:pane-1:1', summary: '테스트 3개 추가' }, 9) },
    });
    const [id, state, dismissAfter] = native!.endActivity.mock.calls[0]!;
    expect(id).toBe('mighty-live');
    expect(JSON.parse(state!).tasks[0]).toEqual(
      expect.objectContaining({ id: 'live:pair-b:pane-1', phase: 'completed', resultLine: '테스트 3개 추가' }),
    );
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
    expect(categories.map((category) => category.id)).toEqual(['permission-claude', 'permission-antigravity', 'permission-antigravityOnce', 'question-text']);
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

  it('ends every Live Activity when the switch goes off', async () => {
    const { runtime, native } = load();
    runtime.clearAllLiveProgress();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(native!.endAll).toHaveBeenCalledTimes(1);
  });
});

describe('MC-287: updates through the relay while the app is closed', () => {
  const LIVE = 'AB'.repeat(32);

  function relayAnswers(): jest.Mock {
    const fetch = jest.fn(async (_url: string, _init: { method: string; body?: string }) => ({ status: 204, json: async () => ({}) }));
    (globalThis as { fetch?: unknown }).fetch = fetch;
    return fetch;
  }

  it('gives the relay the activity token, asks the host for liveActivity, and hands the widget the keys and words', async () => {
    const { runtime, native, lease } = load();
    const fetch = relayAnswers();
    const registerPush = jest.fn(async () => ({ ok: true }));
    lease.clients['pair-b'] = { info: async () => ({ capabilities: ['push'] }), registerPush };
    const stop = await runtime.startPush();
    expect(native!.startTokenDelivery).toHaveBeenCalledTimes(1);
    expect(runtime.registerKinds()).not.toContain('liveActivity');

    native!.tokenListeners[0]!({ token: LIVE });
    expect(runtime.currentLiveActivityToken()).toBe(LIVE.toLowerCase());
    expect(runtime.registerKinds()).toEqual(expect.arrayContaining(['progress', 'liveActivity']));
    expect(await runtime.syncAllHosts()).toBe(true);
    const put = fetch.mock.calls.find(([, init]) => init.method === 'PUT');
    expect(put?.[0]).toBe(`https://relay.example/push/v1/handles/${seal.handle}`);
    expect(JSON.parse(put![1].body!)).toEqual({ fcmToken: 'fcm-token-1', liveActivityToken: LIVE.toLowerCase() });
    expect(registerPush).toHaveBeenCalledWith(
      expect.objectContaining({ handle: seal.handle, kinds: expect.arrayContaining(['liveActivity']) }),
      expect.any(AbortSignal),
    );

    const config = JSON.parse(native!.setRemoteConfig.mock.calls.at(-1)![0]) as {
      keys: Array<{ storageId: string; handle: string; key: string }>;
      texts: { tasks: string; rowsMore: string; phases: Record<string, string>; buttons: Record<string, Array<{ id: string }>> };
    };
    const { toBase64 } = require('@/api/relay/crypto') as typeof import('@/api/relay/crypto');
    expect(config.keys).toEqual([{ storageId: 'pair-b', handle: seal.handle, key: toBase64(pushKey(seal.deviceToken, seal.clientId)) }]);
    expect(config.texts.tasks).toBe('작업 {count}개');
    expect(config.texts.rowsMore).toBe('+{count}단계 더');
    expect(config.texts.phases['waiting']).toBe(t('phone.push.phase.waiting'));
    expect(config.texts.buttons['claude']!.map((b) => b.id)).toEqual(['allow', 'deny']);

    // The activity ended: the relay forgets the token and the host stops sending.
    native!.tokenListeners[0]!({ token: '' });
    expect(runtime.registerKinds()).not.toContain('liveActivity');
    fetch.mockClear();
    await runtime.syncAllHosts();
    const cleared = fetch.mock.calls.find(([, init]) => init.method === 'PUT');
    expect(JSON.parse(cleared![1].body!)).toEqual({ fcmToken: 'fcm-token-1', liveActivityToken: null });
    stop();
  });

  it('an Android phone never names a Live Activity token', async () => {
    const { runtime, lease } = load('android', null);
    const fetch = relayAnswers();
    lease.clients['pair-b'] = { info: async () => ({ capabilities: ['push'] }), registerPush: jest.fn(async () => ({ ok: true })) };
    await runtime.syncAllHosts('fcm-token-2');
    const put = fetch.mock.calls.find(([, init]) => init.method === 'PUT');
    expect(JSON.parse(put![1].body!)).toEqual({ fcmToken: 'fcm-token-2' });
    expect(runtime.registerKinds()).not.toContain('liveActivity');
  });
});
