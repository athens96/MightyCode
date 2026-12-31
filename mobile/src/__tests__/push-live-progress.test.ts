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
import { createLiveProgressSync, LIVE_SYNC_REFRESH_MS } from '@/lib/push/live-sync';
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

describe('live progress push parsing', () => {
  const baseProgress: LivePushMessage = {
    v: 1,
    id: 'progress:pane-1:1:2',
    kind: PUSH_PROGRESS_KIND,
    hostId: 'host-1',
    hostName: 'Mac Studio',
    workspace: 'mightycode',
    title: 'Claude 1',
    summary: 'npm test 실행 중',
    sessionId: 'pane-1',
    progress: {
      percent: 65,
      phase: 'verifying',
      step: 3,
      total: 5,
      label: '테스트 검증',
      startedAtMs: 1_760_000_000_000,
    },
    at: '2026-12-02T03:00:00Z',
  };

  it('parses valid progress pushes via parseAnyPushMessage while keeping parsePushMessage strict', () => {
    const bytes = utf8Encode(JSON.stringify(baseProgress));
    expect(parseAnyPushMessage(bytes)).toEqual(baseProgress);
    expect(parsePushMessage(bytes)).toBeNull();
  });

  it('accepts optional progress metadata on standard PushMessage without altering messages lacking it', () => {
    const doneWithProgress: PushMessage = {
      v: 1,
      id: 'run:pane-1:1:completed',
      kind: 'completed',
      hostId: 'host-1',
      hostName: 'Mac Studio',
      workspace: 'demo',
      title: 'Claude 1',
      summary: 'All checks passed',
      sessionId: 'pane-1',
      progress: { percent: 100, phase: 'completed', step: 5, total: 5 },
      at: '2026-12-02T03:05:00Z',
    };
    expect(parsePushMessage(utf8Encode(JSON.stringify(doneWithProgress)))).toEqual(doneWithProgress);
  });

  it('rejects malformed progress payloads', () => {
    const parse = (value: unknown) => parseAnyPushMessage(utf8Encode(JSON.stringify(value)));
    expect(parse({ ...baseProgress, progress: undefined })).toBeNull();
    expect(parse({ ...baseProgress, progress: { percent: 101, phase: 'working' } })).toBeNull();
    expect(parse({ ...baseProgress, progress: { percent: -1, phase: 'working' } })).toBeNull();
    expect(parse({ ...baseProgress, progress: { percent: 50.5, phase: 'working' } })).toBeNull();
    expect(parse({ ...baseProgress, progress: { percent: 50, phase: 'flying' } })).toBeNull();
    expect(parse({ ...baseProgress, progress: { percent: 50, phase: 'working', step: 6, total: 5 } })).toBeNull();
    expect(parse({ ...baseProgress, progress: { percent: 50, phase: 'working', label: 'a'.repeat(81) } })).toBeNull();
    expect(parse({ ...baseProgress, permission: { requestId: 'r', runId: 'u', buttons: 'claude' } })).toBeNull();
    expect(parsePushProgress({ percent: 40, phase: 'working', startedAtMs: -5 })).toBeNull();
  });

  it('reads the order number and the card timeout, clamping the timeout', () => {
    expect(parsePushProgress({ percent: 40, phase: 'working', seq: 7, timeoutMs: 600_000 })).toEqual(
      expect.objectContaining({ seq: 7, timeoutMs: 600_000 }),
    );
    expect(parsePushProgress({ percent: 40, phase: 'working', seq: 0 })).toBeNull();
    expect(parsePushProgress({ percent: 40, phase: 'working', seq: 1.5 })).toBeNull();
    expect(parsePushProgress({ percent: 40, phase: 'working', timeoutMs: 1 })?.timeoutMs).toBe(60_000);
    expect(parsePushProgress({ percent: 40, phase: 'working', timeoutMs: 10 * 60 * 60_000 })?.timeoutMs).toBe(30 * 60_000);
    expect(parsePushProgress({ percent: 40, phase: 'working' })?.seq).toBeUndefined();
  });
});

describe('Uber/KakaoMap live progress presentation model', () => {
  it('builds a crisp single-line status, progress readout, segments, and milestones for active work', () => {
    const message: LivePushMessage = {
      v: 1,
      id: 'progress:pane-1:1:3',
      kind: 'progress',
      hostId: 'host-1',
      hostName: 'Mac Studio',
      workspace: 'mightycode',
      title: 'Claude 1 · 푸시 개선',
      summary: 'src/lib/push/runtime.ts\n테스트 검증 중',
      sessionId: 'pane-1',
      progress: {
        percent: 62,
        phase: 'verifying',
        step: 3,
        total: 5,
        label: '테스트 검증',
        startedAtMs: 1_760_000_000_000,
      },
      at: '2026-12-02T03:00:00Z',
    };
    const spec = buildLiveProgressSpec(message, 'pair-a');

    expect(spec.id).toBe(liveSlotId('pair-a', 'pane-1'));
    expect(spec.tag).toBe(LIVE_NOTIFICATION_TAG);
    expect(spec.channelId).toBe(CHANNEL_LIVE);
    expect(spec.groupId).toBe(hostGroupId('pair-a'));
    expect(spec.badgeLabel).toBe(t('phone.push.phase.verifying'));
    expect(spec.statusLine).toBe(`${t('phone.push.phase.verifying')} · Claude 1 · 푸시 개선`);
    expect(spec.progressText).toBe('3/5');
    expect(spec.shortCriticalText).toBe('3/5');
    expect([...spec.shortCriticalText].length).toBeLessThanOrEqual(7);
    // Multi-line summary is normalized into one crisp line for the notification card.
    expect(spec.contentLine).toBe('src/lib/push/runtime.ts 테스트 검증 중');
    expect(spec.subText).toBe('Mac Studio · mightycode');
    expect(spec.ongoing).toBe(true);
    expect(spec.autoCancel).toBe(false);
    expect(spec.requestPromotedOngoing).toBe(true);
    expect(spec.deepLink).toBe('mightycode://host/pair-a/session/pane-1');

    // Segmented route line sums to exactly 100 and carries 5 step segments + 6 milestone stops.
    expect(spec.segments).toHaveLength(5);
    expect(spec.segments.reduce((sum, seg) => sum + seg.weight, 0)).toBe(100);
    expect(spec.milestones).toHaveLength(6);
    expect(spec.milestones[0]?.position).toBe(0);
    expect(spec.milestones.at(-1)?.position).toBe(100);
    // Steps 1 and 2 are done: the start and the two boundaries after them are reached; step 3 is in progress.
    expect(spec.milestones.filter((m) => m.reached).length).toBe(3);
    expect(spec.steps.map((s) => s.state)).toEqual(['done', 'done', 'current', 'pending', 'pending']);
    expect(spec.steps[2]?.kind).toBe('verify');
    expect(spec.trackPercent).toBe(50);
  });

  it('keeps Android 16 shortCriticalText within 7 scalars across all phases and locales', () => {
    for (const lang of ['ko', 'en', 'ja', 'zh'] as const) {
      resetLanguage(lang);
      for (const phase of ['starting', 'analyzing', 'working', 'verifying', 'waiting', 'finishing', 'completed', 'failed', 'stopped'] as const) {
        const chip = shortCriticalTextFor(phase, 74, 3, 5);
        expect([...chip].length).toBeGreaterThan(0);
        expect([...chip].length).toBeLessThanOrEqual(7);
      }
    }
    resetLanguage('ko');
  });

  it('maps settled completed, failed, and waiting pushes onto the matching visual track states', () => {
    const base: PushMessage = {
      v: 1,
      id: 'run:pane-1:1:completed',
      kind: 'completed',
      hostId: 'host-1',
      hostName: 'Mac',
      workspace: 'demo',
      title: 'Claude 1',
      summary: 'All 114 suites green',
      sessionId: 'pane-1',
      at: '2026-12-02T03:05:00Z',
    };
    const done = buildSettledProgressSpec(base, 'pair-a', { percent: 82, step: 4, total: 5 });
    expect(done.phase).toBe('completed');
    expect(done.percent).toBe(100);
    expect(done.accentColor).toBe('#08804A');
    expect(done.ongoing).toBe(false);
    expect(done.autoCancel).toBe(true);
    expect(done.requestPromotedOngoing).toBe(false);
    expect(done.milestones.every((m) => m.reached)).toBe(true);

    const failed = buildSettledProgressSpec({ ...base, kind: 'failed', summary: 'exit code 1' }, 'pair-a', { percent: 70 });
    expect(failed.phase).toBe('failed');
    expect(failed.percent).toBe(70);
    expect(failed.accentColor).toBe('#D42F22');
    expect(failed.ongoing).toBe(false);
    expect(failed.segments.reduce((s, seg) => s + seg.weight, 0)).toBe(100);

    const waiting = buildSettledProgressSpec(
      { ...base, kind: 'permission', summary: 'git push', permission: { requestId: 'r1', runId: 'u1', buttons: 'claude' } },
      'pair-a',
      { percent: 45, step: 2, total: 5 },
    );
    expect(waiting.phase).toBe('waiting');
    expect(waiting.percent).toBe(45);
    expect(waiting.accentColor).toBe('#FFA81F');
    expect(waiting.ongoing).toBe(true);
    expect(waiting.sortKey < done.sortKey).toBe(true);
  });

  it('orders Android notification sort keys attention < live < work and enriches visual meta', () => {
    expect(sortKeyFor('attention', 'p1') < sortKeyFor('live', 'p1')).toBe(true);
    expect(sortKeyFor('live', 'p1') < sortKeyFor('work', 'p1')).toBe(true);
    expect(channelName(CHANNEL_LIVE)).toBe(t('phone.push.channel.live'));

    const meta = notificationVisualMeta('permission', 'pair-a', 'pane-1', '2026-12-02T03:00:00Z');
    expect(meta.color).toBe('#FFA81F');
    expect(meta.groupId).toBe('mightycode:host:pair-a');
    expect(meta.sortKey).toBe('0-pane-1');
    expect(meta.category).toBe('msg');
    expect(meta.timestamp).toBe(Date.parse('2026-12-02T03:00:00Z'));

    expect(buildSegments('working', 55).reduce((s, seg) => s + seg.weight, 0)).toBe(100);
    // No steps: one plain bar, its two ends and nothing between (MC-275).
    expect(buildSegments('working', 55)).toHaveLength(1);
    expect(buildMilestones('working', 55)).toHaveLength(2);
  });

  it('extracts step-accurate live specs from MobileSessionDetail Mighty progress and MobileLoop', () => {
    const state: Pick<MobileState, 'hostName' | 'workspaces'> = {
      hostName: 'Studio',
      workspaces: [{ id: 'ws-1', name: 'app', path: '/app' }],
    };
    const session: MobileSessionSummary = {
      id: 'pane-9',
      workspaceId: 'ws-1',
      title: 'Fix push UX',
      kind: 'claude',
      provider: 'claude',
      model: 'opus',
      status: 'running',
      revision: 4,
      updatedAt: '2026-12-02T03:00:00Z',
      pendingPermissions: 0,
      pendingQuestions: 0,
      queued: 0,
      terminal: false,
    };
    const detail = {
      protocol: 1,
      revision: 4,
      session,
      entries: [],
      permissions: [],
      queued: [],
      mighty: {
        style: 'cli',
        runs: [
          {
            id: 'run-1',
            input: 'upgrade notifications',
            status: 'running',
            blocks: [],
            progress: {
              title: 'Progress',
              heading: 'Req 1',
              request: 'upgrade notifications',
              stateWord: 'running',
              status: 'running',
              running: true,
              hidden: 0,
              rows: [
                { index: 0, text: 'Read push module', state: 'done', startedAt: 1_760_000_000_000 },
                { index: 1, text: 'Run jest test suite', state: 'current' },
                { index: 2, text: 'Commit branch', state: 'pending' },
              ],
            },
          },
        ],
      },
    } as MobileSessionDetail;

    const sessionSpec = buildLiveProgressFromSession('host-1', state, session, detail);
    expect(sessionSpec).not.toBeNull();
    expect(sessionSpec!.step).toBe(2);
    expect(sessionSpec!.total).toBe(3);
    expect(sessionSpec!.percent).toBe(50);
    expect(sessionSpec!.phase).toBe('verifying');
    expect(sessionSpec!.contentLine).toBe('Run jest test suite');

    const loop: MobileLoop = {
      id: 'loop-7',
      paneId: 'pane-loop',
      workspaceId: 'ws-1',
      workspace: 'app',
      title: 'Android Push Goal',
      goal: 'Upgrade Android push notifications',
      state: 'running',
      phase: 'verify',
      criteria: [
        { id: 'c1', text: 'mobile tests', check: { kind: 'cmd' }, level: 'must', status: 'passed' },
        { id: 'c2', text: 'relay tests', check: { kind: 'cmd' }, level: 'must', status: 'passed' },
        { id: 'c3', text: 'rust tests', check: { kind: 'cmd' }, level: 'must', status: 'pending' },
      ],
      limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 10 },
      iterations: [],
      guard: { protectedFiles: 0, touched: [], testsAtStart: 10, testsNow: 12, skipsAdded: 0, flags: [] },
      costUsd: 0.4,
      startedAt: '2026-12-02T02:55:00Z',
      progress: {
        step: 'verify',
        since: '2026-12-02T03:00:00Z',
        checks: [{ id: 'c3', state: 'running', line: 'cargo test -p mighty-remote' }],
      },
    };
    const loopSpec = buildLiveProgressFromLoop('host-1', 'Studio', loop);
    expect(loopSpec).not.toBeNull();
    expect(loopSpec!.step).toBe(3);
    expect(loopSpec!.total).toBe(3);
    expect(loopSpec!.phase).toBe('verifying');
    expect(loopSpec!.contentLine).toBe('cargo test -p mighty-remote');
    expect(loopSpec!.deepLink).toBe('mightycode://host/host-1/loop/loop-7');
  });
});

describe('liveProgressSettings & LiveProgressSync coordinator', () => {
  function memoryStore(): SecretStore & { items: Map<string, string> } {
    const items = new Map<string, string>();
    return {
      items,
      getItemAsync: async (key) => items.get(key) ?? null,
      setItemAsync: async (key, value) => void items.set(key, value),
      deleteItemAsync: async (key) => void items.delete(key),
    };
  }

  it('defaults to enabled, persists changes, and never overwrites unreadable storage', async () => {
    expect(parseLiveProgressSettings(null)).toEqual(DEFAULT_LIVE_PROGRESS_SETTINGS);
    expect(parseLiveProgressSettings('{bad')).toEqual(DEFAULT_LIVE_PROGRESS_SETTINGS);
    const store = memoryStore();
    const settings = createLiveProgressSettings(store);
    await settings.ready;
    expect(settings.get().enabled).toBe(true);
    await settings.setEnabled(false);
    expect(JSON.parse(store.items.get(LIVE_PROGRESS_SETTINGS_KEY)!)).toEqual({ enabled: false, layout: 'cards' });

    const brokenStore: SecretStore = {
      ...store,
      getItemAsync: async () => {
        throw new Error('locked');
      },
    };
    const safe = createLiveProgressSettings(brokenStore);
    await safe.ready;
    await safe.setEnabled(true);
    expect(JSON.parse(store.items.get(LIVE_PROGRESS_SETTINGS_KEY)!)).toEqual({ enabled: false, layout: 'cards' });
  });

  it('reconciles running/waiting sessions, deduplicates unchanged updates, respects viewing & mute, and caps cards', async () => {
    const shown: LiveProgressSpec[] = [];
    const cancelled: string[] = [];
    const sync = createLiveProgressSync(
      {
        show: (spec) => void shown.push(spec),
        cancel: (id) => void cancelled.push(id),
      },
      MAX_LIVE_NOTIFICATIONS,
    );

    const makeSession = (id: string, overrides: Partial<MobileSessionSummary> = {}): MobileSessionSummary => ({
      id,
      workspaceId: 'ws-1',
      title: `Task ${id}`,
      kind: 'claude',
      provider: 'claude',
      model: 'opus',
      status: 'running',
      revision: 1,
      updatedAt: `2026-12-02T03:00:0${id.slice(-1)}Z`,
      pendingPermissions: 0,
      pendingQuestions: 0,
      queued: 0,
      terminal: false,
      ...overrides,
    });

    const state: MobileState = {
      protocol: 1,
      revision: 1,
      hostName: 'Mac Studio',
      workspaces: [
        { id: 'ws-1', name: 'main', path: '/main' },
        { id: 'ws-muted', name: 'quiet', path: '/quiet' },
      ],
      sessions: [
        makeSession('p1'),
        makeSession('p2', { pendingPermissions: 1 }),
        makeSession('p3'),
        makeSession('p4'),
        makeSession('p5', { workspaceId: 'ws-muted' }),
        makeSession('p6', { status: 'completed' }),
      ],
    };

    const snapshot = {
      hosts: [{ id: 'h1', name: 'Mac Studio' }],
      states: { h1: state },
      details: {},
      loopsByHost: {},
      viewing: { storageId: 'h1', sessionId: 'p1' },
      enabled: true,
      isWorkspaceMuted: (_h: string, wsId: string) => wsId === 'ws-muted',
    };

    const first = await sync.reconcile(snapshot);
    // p1 is viewed, p5 is muted, p6 is completed -> p2 (waiting, priority 0), p4, p3 shown (3 cards max).
    expect(first).toEqual({ shown: 3, cancelled: 0 });
    expect(shown.map((s) => s.id)).toEqual([
      liveSlotId('h1', 'p2'),
      liveSlotId('h1', 'p4'),
      liveSlotId('h1', 'p3'),
    ]);
    expect(liveProgressSignature(shown[0]!)).not.toBe(liveProgressSignature(shown[1]!));

    // Reconciling the exact same state again produces zero native bridge traffic.
    const second = await sync.reconcile(snapshot);
    expect(second).toEqual({ shown: 0, cancelled: 0 });

    // Disabling live progress cancels all 3 active cards cleanly.
    const disabled = await sync.reconcile({ ...snapshot, enabled: false });
    expect(disabled).toEqual({ shown: 0, cancelled: 3 });
    expect(cancelled).toHaveLength(3);

    // An unchanged card is drawn again once the refresh interval passed, so its Android timeout never ends a live run.
    const shownBefore = shown.length;
    let clock = 0;
    const later = createLiveProgressSync({ show: (spec) => void shown.push(spec), cancel: () => undefined }, MAX_LIVE_NOTIFICATIONS, () => clock);
    await later.reconcile(snapshot);
    const drawn = shown.length - shownBefore;
    clock = LIVE_SYNC_REFRESH_MS - 1;
    expect(await later.reconcile(snapshot)).toEqual({ shown: 0, cancelled: 0 });
    clock = LIVE_SYNC_REFRESH_MS + 1;
    expect(await later.reconcile(snapshot)).toEqual({ shown: drawn, cancelled: 0 });
  });
});

describe('runtime end-to-end live progress flow', () => {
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

  const question = (requestId: string, nonce: number, extra: Record<string, unknown> = {}) =>
    sealMessage(
      {
        v: 1, id: `request:run-1:${requestId}`, kind: 'question', hostId: 'host-1', hostName: 'Mac Studio', workspace: 'mightycode',
        title: 'Claude 1', summary: '어느 색으로 할까요?', sessionId: 'pane-1',
        ask: { requestId, runId: 'run-1', options: ['파랑', '빨강'], count: 2 }, at: '2026-12-02T03:01:00Z', ...extra,
      },
      nonce,
    );
  const resolved = (requestId: string, nonce: number) =>
    sealMessage(
      {
        v: 1, id: `resolved:request:run-1:${requestId}`, kind: 'resolved', hostId: 'host-1', hostName: '', workspace: '', title: '', summary: '',
        sessionId: 'pane-1', at: '2026-12-02T03:02:00Z',
      },
      nonce,
    );
  const push = (envelope: string) => ({ data: { v: '1', h: seal.handle, p: envelope } });

  it('asks a question on the task\'s card, and takes that card down once it is answered elsewhere (MC-569, MC-580)', async () => {
    const { runtime, notifeeMock, nativeMock } = loadRuntime(true);
    const asking: Array<Record<string, string>> = [];
    const showOutcome = jest.fn(() => true);
    Object.assign(nativeMock!.mod, { askingCards: () => asking, showOutcome });
    await runtime.showPush(push(question('q1', 0x61)));
    const card = nativeMock!.shown[0]!;
    expect(card.layout).toBe('cards');
    expect(card.question).toBe('어느 색으로 할까요?');
    expect(card.actions.map((a) => a.title)).toEqual(['파랑', '빨강', '직접 쓰기', '열기']);
    expect(card.target).toMatchObject({ requestId: 'q1', runId: 'run-1' });
    expect(notifeeMock.displayNotification).not.toHaveBeenCalled();

    // Another request of the same pane stays answerable too: a notification of its own, with the same buttons.
    asking.push({ id: card.id, tag: card.tag, storageId: 'pair-a', sessionId: 'pane-1', requestId: 'q1', runId: 'run-1' });
    await runtime.showPush(push(question('q2', 0x62)));
    expect(nativeMock!.shown).toHaveLength(1);
    expect(notifeeMock.displayNotification).toHaveBeenCalledTimes(1);
    const actions = notifeeMock.displayNotification.mock.calls[0][0].android.actions as Array<{ title: string; input?: boolean }>;
    expect(actions.map((a) => [a.title, a.input === true])).toEqual([['파랑', false], ['빨강', false], ['직접 쓰기', true]]);

    await runtime.showPush(push(resolved('q1', 0x63)));
    expect(nativeMock!.cancelled).toEqual([{ id: card.id, tag: card.tag }]);
    expect(showOutcome).not.toHaveBeenCalled();
  });

  it('takes down a card this phone answered too, and leaves one that moved on (MC-580)', async () => {
    const { runtime, nativeMock } = loadRuntime(true);
    // The card no longer asks (it says what was sent), so the module does not list it; the outcome finds it by its request.
    const showOutcome = jest.fn((_id: string, _tag: string, _text: string, _keep: boolean, requestId: string | null) => requestId === 'q1');
    Object.assign(nativeMock!.mod, { askingCards: () => [], showOutcome });
    await runtime.showPush(push(question('q1', 0x67)));
    const card = nativeMock!.shown[0]!;
    await runtime.showPush(push(resolved('q-other', 0x68)));
    expect(nativeMock!.cancelled).toEqual([]);
    await runtime.showPush(push(resolved('q1', 0x69)));
    expect(nativeMock!.cancelled).toEqual([{ id: card.id, tag: card.tag }]);
  });

  it('takes down a card whose question was answered while it was being drawn (MC-580)', async () => {
    const { runtime, nativeMock } = loadRuntime(true);
    const draw = nativeMock!.mod.showProgress as jest.Mock;
    let answered: Promise<void> | undefined;
    draw.mockImplementationOnce((payload) => {
      nativeMock!.shown.push(payload);
      answered = runtime.showPush(push(resolved('q1', 0x6a)));
      return true;
    });
    // The system does not list the card yet when the answer comes.
    Object.assign(nativeMock!.mod, { askingCards: () => [], showOutcome: () => false });
    const { workspaceMute } = require('@/lib/push/workspace-mute') as typeof import('@/lib/push/workspace-mute');
    jest.spyOn(workspaceMute, 'shouldShow').mockResolvedValue(true);
    await runtime.showPush(push(question('q1', 0x6b)));
    await answered;
    await runtime.showPush(push(question('q1', 0x6c)));
    expect(nativeMock!.shown).toHaveLength(1);
  });

  it('does not bring the waiting card back with an update sent before the answer (MC-580)', async () => {
    const { runtime, nativeMock } = loadRuntime(true);
    Object.assign(nativeMock!.mod, { askingCards: () => [], showOutcome: () => true });
    const update = (phase: string, seq: number, at: string) =>
      push(
        sealMessage(
          {
            v: 1, id: `progress:pane-1:1:${seq}`, kind: 'progress', hostId: 'host-1', hostName: 'Mac Studio', workspace: 'mightycode',
            title: 'Claude 1', summary: '', sessionId: 'pane-1', progress: { percent: 40, phase, step: 2, total: 5, seq }, at,
          },
          0x70 + seq,
        ),
      );
    await runtime.showPush(push(question('q1', 0x6d)));
    await runtime.showPush(push(resolved('q1', 0x6e)));
    await runtime.showPush(update('waiting', 1, '2026-12-02T03:01:01Z'));
    expect(nativeMock!.shown).toHaveLength(1);
    // What the run says next draws its card again, as does a later wait.
    await runtime.showPush(update('working', 2, '2026-12-02T03:02:01Z'));
    await runtime.showPush(update('waiting', 3, '2026-12-02T03:05:00Z'));
    expect(nativeMock!.shown.map((shown) => shown.phase)).toEqual(['waiting', 'working', 'waiting']);
  });

  it('keeps an alert that is no pane\'s request off the card (MC-580)', async () => {
    const { runtime, notifeeMock, nativeMock } = loadRuntime(true);
    await runtime.showPush(
      push(
        sealMessage(
          {
            v: 1, id: 'progress:pane-1:1:1', kind: 'progress', hostId: 'host-1', hostName: 'Mac Studio', workspace: 'mightycode', title: 'Claude 1',
            summary: '', sessionId: 'pane-1', progress: { percent: 40, phase: 'working', step: 2, total: 5 }, at: '2026-12-02T03:00:00Z',
          },
          0x7a,
        ),
      ),
    );
    await runtime.showPush(push(question('q1', 0x7b, { id: 'host:wait:loop:l1:proposal:1', ask: undefined, workspace: '' })));
    await runtime.showPush(
      push(question('q1', 0x7c, { id: 'host:permission:1', kind: 'permission', ask: undefined, permission: { requestId: '', runId: '', buttons: 'none' } })),
    );
    expect(nativeMock!.shown).toHaveLength(1);
    expect(notifeeMock.displayNotification).toHaveBeenCalledTimes(2);
  });

  it('never asks a question that was answered before its push came', async () => {
    const { runtime, notifeeMock, nativeMock } = loadRuntime(true);
    await runtime.showPush(push(resolved('q1', 0x64)));
    await runtime.showPush(push(question('q1', 0x65)));
    expect(nativeMock!.shown).toHaveLength(0);
    expect(notifeeMock.displayNotification).not.toHaveBeenCalled();
  });

  it('draws the shown cards the chosen way, and the next ones too (MC-569)', async () => {
    const { runtime, settings, nativeMock } = loadRuntime(true);
    const setCardLayout = jest.fn(() => true);
    Object.assign(nativeMock!.mod, { setCardLayout });
    await runtime.chooseLiveCardLayout('board');
    expect(setCardLayout).toHaveBeenCalledWith('board');
    expect(settings.liveProgressSettings.get()).toEqual({ enabled: true, layout: 'board' });
    await runtime.showPush(push(question('q1', 0x66)));
    expect(nativeMock!.shown[0]!.layout).toBe('board');
  });

  it('renders native Uber progress -> pauses amber on permission -> morphs to 100% green on completion', async () => {
    const { runtime, notifeeMock, nativeMock } = loadRuntime(true);

    // 1. Live progress arrives while agent runs step 2/4
    const progressEnv = sealMessage({
      v: 1,
      id: 'progress:pane-1:1:1',
      kind: 'progress',
      hostId: 'host-1',
      hostName: 'Mac Studio',
      workspace: 'mightycode',
      title: 'Claude 1',
      summary: 'Editing notification.ts',
      sessionId: 'pane-1',
      progress: { percent: 45, phase: 'working', step: 2, total: 4, label: '코드 구현', startedAtMs: 1_760_000_000_000 },
      at: '2026-12-02T03:00:00Z',
    });
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: progressEnv } });

    expect(nativeMock!.shown).toHaveLength(1);
    expect(nativeMock!.shown[0]!.percent).toBe(45);
    expect(nativeMock!.shown[0]!.phase).toBe('working');
    expect(nativeMock!.shown[0]!.progressText).toBe('2/4');
    expect(nativeMock!.shown[0]!.requestPromotedOngoing).toBe(true);
    expect(notifeeMock.displayNotification).not.toHaveBeenCalled();

    // 2. Permission request arrives -> the task's own card asks it, with no second notification (MC-569)
    const permEnv = sealMessage(
      {
        v: 1,
        id: 'request:run-1:req-9',
        kind: 'permission',
        hostId: 'host-1',
        hostName: 'Mac Studio',
        workspace: 'mightycode',
        title: 'Claude 1',
        summary: 'npm test',
        sessionId: 'pane-1',
        permission: { requestId: 'req-9', runId: 'run-1', buttons: 'claude' },
        at: '2026-12-02T03:01:00Z',
      },
      0x56,
    );
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: permEnv } });

    expect(nativeMock!.shown).toHaveLength(2);
    expect(nativeMock!.shown[1]!.phase).toBe('waiting');
    expect(nativeMock!.shown[1]!.accentColor).toBe('#FFA81F');
    expect(nativeMock!.shown[1]!.percent).toBe(45);
    expect(nativeMock!.shown[1]!.channelId).toBe('attention');
    expect(nativeMock!.shown[1]!.onlyAlertOnce).toBe(false);
    expect(notifeeMock.displayNotification).not.toHaveBeenCalled();

    // 3. Task completes -> morphs the exact same live slot to 100% emerald green settled card!
    const doneEnv = sealMessage(
      {
        v: 1,
        id: 'run:pane-1:1:completed',
        kind: 'completed',
        hostId: 'host-1',
        hostName: 'Mac Studio',
        workspace: 'mightycode',
        title: 'Claude 1',
        summary: 'All tests green',
        sessionId: 'pane-1',
        at: '2026-12-02T03:02:00Z',
      },
      0x57,
    );
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: doneEnv } });

    expect(nativeMock!.shown).toHaveLength(3);
    expect(nativeMock!.shown[2]!.id).toBe(nativeMock!.shown[0]!.id);
    expect(nativeMock!.shown[2]!.phase).toBe('completed');
    expect(nativeMock!.shown[2]!.percent).toBe(100);
    expect(nativeMock!.shown[2]!.accentColor).toBe('#08804A');
    expect(nativeMock!.shown[2]!.ongoing).toBe(false);
    expect(nativeMock!.shown[2]!.autoCancel).toBe(true);
    expect(nativeMock!.shown[2]!.channelId).toBe('work');

    // 4. A `stopped` that comes after the result does not take the result away.
    const cancelled = nativeMock!.cancelled.length;
    const lateStop = sealMessage(
      {
        v: 1,
        id: 'progress:pane-1:1:9:stopped',
        kind: 'progress',
        hostId: 'host-1',
        hostName: 'Mac Studio',
        workspace: 'mightycode',
        title: 'Claude 1',
        summary: '',
        sessionId: 'pane-1',
        progress: { percent: 45, phase: 'stopped' },
        at: '2026-12-02T03:02:05Z',
      },
      0x5a,
    );
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: lateStop } });
    expect(nativeMock!.cancelled).toHaveLength(cancelled);
  });

  it('cancels live notification on stopped phase and drops progress pushes when disabled', async () => {
    const { runtime, settings, nativeMock } = loadRuntime(true);
    const startEnv = sealMessage({
      v: 1,
      id: 'progress:pane-2:1:1',
      kind: 'progress',
      hostId: 'host-1',
      hostName: 'Mac',
      workspace: 'demo',
      title: 'Claude 2',
      summary: 'Analyzing files',
      sessionId: 'pane-2',
      progress: { percent: 25, phase: 'analyzing' },
      at: '2026-12-02T03:00:00Z',
    });
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: startEnv } });
    expect(nativeMock!.shown).toHaveLength(1);

    const stopEnv = sealMessage(
      {
        v: 1,
        id: 'progress:pane-2:1:2:stopped',
        kind: 'progress',
        hostId: 'host-1',
        hostName: 'Mac',
        workspace: 'demo',
        title: 'Claude 2',
        summary: '',
        sessionId: 'pane-2',
        progress: { percent: 25, phase: 'stopped' },
        at: '2026-12-02T03:00:30Z',
      },
      0x58,
    );
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: stopEnv } });
    expect(nativeMock!.cancelled).toEqual([{ id: liveSlotId('pair-a', 'pane-2'), tag: LIVE_NOTIFICATION_TAG }]);

    await settings.liveProgressSettings.setEnabled(false);
    const ignoredEnv = sealMessage(
      {
        v: 1,
        id: 'progress:pane-2:2:1',
        kind: 'progress',
        hostId: 'host-1',
        hostName: 'Mac',
        workspace: 'demo',
        title: 'Claude 2',
        summary: 'Should be skipped',
        sessionId: 'pane-2',
        progress: { percent: 30, phase: 'working' },
        at: '2026-12-02T03:01:00Z',
      },
      0x59,
    );
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: ignoredEnv } });
    expect(nativeMock!.shown).toHaveLength(1);
  });

  it('falls back to Notifee Android progress bar when the native module is unavailable', async () => {
    const { runtime, notifeeMock } = loadRuntime(false);
    const env = sealMessage({
      v: 1,
      id: 'progress:pane-3:1:1',
      kind: 'progress',
      hostId: 'host-1',
      hostName: 'Mac',
      workspace: 'demo',
      title: 'Claude 3',
      summary: 'Running tests',
      sessionId: 'pane-3',
      progress: { percent: 78, phase: 'verifying', startedAtMs: 1_760_000_000_000 },
      at: '2026-12-02T03:00:00Z',
    });
    await runtime.showPush({ data: { v: '1', h: seal.handle, p: env } });

    expect(notifeeMock.displayNotification).toHaveBeenCalledTimes(1);
    const shown = notifeeMock.displayNotification.mock.calls[0][0];
    expect(shown.android.channelId).toBe(CHANNEL_LIVE);
    expect(shown.android.ongoing).toBe(true);
    expect(shown.android.onlyAlertOnce).toBe(true);
    expect(shown.android.progress).toEqual({ max: 100, current: 78, indeterminate: false });
    expect(shown.android.showChronometer).toBe(true);
  });
});

describe('Android native live-progress module contract', () => {
  const root = resolve(__dirname, '../..');

  it('declares POST_PROMOTED_NOTIFICATIONS in app.json and ships the Android Kotlin module and layouts', () => {
    const appJson = JSON.parse(readFileSync(resolve(root, 'app.json'), 'utf8')) as {
      expo: { android: { permissions: string[] } };
    };
    expect(appJson.expo.android.permissions).toContain('android.permission.POST_PROMOTED_NOTIFICATIONS');

    const moduleFiles = [
      'modules/live-progress/expo-module.config.json',
      'modules/live-progress/android/build.gradle',
      'modules/live-progress/android/src/main/res/layout/mighty_live_progress_collapsed.xml',
      'modules/live-progress/android/src/main/res/layout/mighty_live_progress_expanded.xml',
      'modules/live-progress/android/src/main/res/drawable/ic_mighty_live_status.xml',
      'modules/live-progress/android/src/main/java/dev/mightycode/liveprogress/ProgressTrackRenderer.kt',
      'modules/live-progress/android/src/main/java/dev/mightycode/liveprogress/ProgressStyleCompat.kt',
      'modules/live-progress/android/src/main/java/dev/mightycode/liveprogress/MightyLiveProgressModule.kt',
    ];
    for (const rel of moduleFiles) {
      expect(existsSync(resolve(root, rel))).toBe(true);
    }

    const compat = readFileSync(
      resolve(root, 'modules/live-progress/android/src/main/java/dev/mightycode/liveprogress/ProgressStyleCompat.kt'),
      'utf8',
    );
    expect(compat).toContain('android.app.Notification\\$ProgressStyle');
    expect(compat).toContain('setRequestPromotedOngoing');
    expect(compat).toContain('setShortCriticalText');
    expect(compat).toContain('setProgressSegments');
    // MC-312: plain segments only (no moving tracker icon, "+N" end icons or points), a time and not a running clock.
    for (const gone of ['setProgressTrackerIcon', 'setProgressStartIcon', 'setProgressEndIcon', 'setProgressPoints', 'setUsesChronometer']) {
      expect(compat).not.toContain(gone);
    }

    const collapsed = readFileSync(
      resolve(root, 'modules/live-progress/android/src/main/res/layout/mighty_live_progress_collapsed.xml'),
      'utf8',
    );
    // MC-285 B: the ring, the current step, the task, the segmented bar.
    expect(collapsed).toContain('mighty_live_ring');
    expect(collapsed).toContain('mighty_live_step_title');
    expect(collapsed).toContain('mighty_live_small');
    expect(collapsed).toContain('mighty_live_bar');
  });
});
