/**
 * UX regression tests for Uber/KakaoMap-grade Android live-progress notifications:
 * 1. Foreground live sync enforces monotonic forward route progression (no jarring backward jumps),
 *    adds gentle tool-step forward glide, and renders a determinate progress bar on Notifee fallback.
 * 2. `PushRoot` applies a `maxWait` cap so continuous agent streaming never starves live updates.
 * 3. Notification previews strip raw Markdown noise while preserving CLI flags/identifiers, and
 *    expanded stage captions show complementary phase info instead of repeating `contentLine`.
 */

import type TestRendererType from 'react-test-renderer';

jest.mock('@react-native-firebase/messaging', () => ({
  getMessaging: jest.fn(() => ({ name: 'messaging' })),
  getToken: jest.fn(async () => 'fcm-token-ux'),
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

import type { MobileSessionDetail, MobileSessionSummary, MobileState } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';
import { KEY_SEPARATOR } from '@/lib/keys';
import {
  buildLiveProgressFromSession,
  buildLiveProgressSpec,
  type LiveProgressSpec,
} from '@/lib/push/live-progress';
import { createLiveProgressSync, type LiveSyncSnapshot } from '@/lib/push/live-sync';
import { liveProgressToNotification } from '@/lib/push/runtime';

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

function makeSession(previewText?: string): MobileSessionSummary {
  const session: MobileSessionSummary = {
    id: 'pane-ux',
    workspaceId: 'ws-1',
    title: 'Android Push UX',
    kind: 'claude',
    provider: 'claude',
    model: 'opus',
    status: 'running',
    pendingPermissions: 0,
    pendingQuestions: 0,
    revision: 1,
    queued: 0,
    terminal: false,
    updatedAt: '2026-12-02T03:00:05Z',
  };
  if (previewText !== undefined) {
    session.preview = { kind: 'assistant', text: previewText };
  }
  return session;
}

function makeDetailWithActivities(session: MobileSessionSummary, summaries: string[]): MobileSessionDetail {
  return {
    protocol: 1,
    revision: summaries.length + 1,
    session,
    entries: [
      { id: 'u1', kind: 'user', text: 'Polish Android live progress' },
      ...summaries.map((summary, idx) => ({
        id: `a-${idx}`,
        kind: 'assistant',
        text: '',
        activity: { id: `act-${idx}`, kind: 'tool', state: 'running', summary },
      })),
    ],
    permissions: [],
    queued: [],
  } as unknown as MobileSessionDetail;
}

describe('Android live progress UX polish', () => {
  afterEach(() => {
    delete (globalThis as { expo?: unknown }).expo;
    jest.useRealTimers();
    resetLanguage('ko');
    const store = jest.requireMock('expo-secure-store') as { items: Map<string, string> };
    store.items.clear();
  });

  it('keeps route progress gliding forward monotonically without backward jumps and shows determinate fallback bar', async () => {
    const shown: LiveProgressSpec[] = [];
    const sync = createLiveProgressSync({
      show: (spec) => {
        shown.push(spec);
      },
      cancel: () => undefined,
    });

    const hostState = (session: MobileSessionSummary, detail?: MobileSessionDetail): LiveSyncSnapshot => ({
      hosts: [{ id: 'h1', name: 'Mac Studio' }],
      states: {
        h1: {
          protocol: 1,
          revision: 1,
          hostName: 'Mac Studio',
          workspaces: [{ id: 'ws-1', name: 'mightycode', path: '/repo' }],
          sessions: [session],
        },
      },
      details: detail ? { [`h1${KEY_SEPARATOR}pane-ux`]: detail } : {},
      loopsByHost: {},
      viewing: null,
      enabled: true,
      isWorkspaceMuted: () => false,
    });

    // Tick 1: just started (empty preview, 0 activities) -> starts smoothly at 12% (`starting`).
    const s1 = makeSession();
    await sync.reconcile(hostState(s1, makeDetailWithActivities(s1, [])));
    expect(shown.at(-1)?.phase).toBe('starting');
    expect(shown.at(-1)?.percent).toBe(12);

    // Tick 2: editing files with 3 tool steps -> glides forward past 58% base (`working`, 64%).
    const s2 = makeSession('Editing runtime.ts');
    await sync.reconcile(hostState(s2, makeDetailWithActivities(s2, ['Edit a.ts', 'Edit b.ts', 'Edit runtime.ts'])));
    expect(shown.at(-1)?.phase).toBe('working');
    expect(shown.at(-1)?.percent).toBe(64);
    // Notifee fallback must show a determinate bar at 64% (NOT a spinning indeterminate marquee).
    const fallbackNotif = liveProgressToNotification(shown.at(-1)!);
    expect(fallbackNotif.android?.progress).toEqual({ max: 100, current: 64, indeterminate: false });

    // Tick 3: running tests -> advances to verifying (90%).
    const s3 = makeSession('Running jest test');
    await sync.reconcile(
      hostState(s3, makeDetailWithActivities(s3, ['Edit a.ts', 'Edit b.ts', 'Edit runtime.ts', 'Running jest test'])),
    );
    expect(shown.at(-1)?.phase).toBe('verifying');
    expect(shown.at(-1)?.percent).toBe(90);

    // Tick 4: quick file read (`analyzing`, raw ~40%) -> monotonic high-water holds at 90% (no jarring jump back!).
    const s4 = makeSession('Reading notification.ts');
    await sync.reconcile(
      hostState(
        s4,
        makeDetailWithActivities(s4, ['Edit a.ts', 'Edit b.ts', 'Edit runtime.ts', 'Running jest test', 'Reading notification.ts']),
      ),
    );
    expect(shown.at(-1)?.phase).toBe('analyzing');
    expect(shown.at(-1)?.percent).toBe(90);
    expect(shown.at(-1)?.progressText).toBe('90%');
    expect(shown.at(-1)?.shortCriticalText).toBe('90%');

    // Run ends -> high-water clears so a brand-new run starts cleanly back at 12%.
    await sync.reconcile({ ...hostState(s4), states: {} });
    await sync.reconcile(hostState(s1, makeDetailWithActivities(s1, [])));
    expect(shown.at(-1)?.percent).toBe(12);
  });

  it('PushRoot updates live progress during continuous streaming instead of starving trailing debounce', async () => {
    jest.resetModules();
    jest.useFakeTimers();
    const nativeMod = installNativeMock();
    const store = jest.requireMock('expo-secure-store') as { items: Map<string, string> };
    store.items.set(LIVE_KEY, JSON.stringify({ enabled: true }));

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
    // Flush initial empty mount reconcile before streaming begins.
    await act(async () => {
      jest.advanceTimersByTime(300);
      await flushMicrotasks();
    });
    nativeMod.showProgress.mockClear();

    // Stream continuous store updates every 100ms (< 250ms debounce) for 1.3s with NO 250ms quiet gap!
    for (let i = 1; i <= 13; i += 1) {
      await act(async () => {
        const state: MobileState = {
          protocol: 1,
          revision: i,
          hostName: 'Mac Studio',
          workspaces: [{ id: 'ws-1', name: 'Demo', path: '/demo' }],
          sessions: [makeSession(`Streaming live edit step ${i}`)],
        };
        useLiveStore.setState({ states: { 'host-1': state }, details: {} });
        jest.advanceTimersByTime(100);
        await flushMicrotasks();
      });
    }

    // maxWait cap (1000ms) must have forced at least one live progress render mid-stream!
    expect(nativeMod.showProgress.mock.calls.length).toBeGreaterThanOrEqual(1);

    await act(async () => {
      renderer.unmount();
      await flushMicrotasks();
    });
  });

  it('strips raw Markdown noise from one-line previews and avoids duplicating contentLine in expanded stageCaption', () => {
    resetLanguage('ko');
    const mdSpec = buildLiveProgressSpec(
      {
        v: 1,
        id: 'progress:pane-1:1:1',
        kind: 'progress',
        hostId: 'h1',
        hostName: 'Mac Studio',
        workspace: 'mightycode',
        title: 'Push UX',
        summary: '## 분석 결과\n- **`runtime.ts`**의 `live_progress_sync()`와 [PR #42](https://example.com/pr/42) 확인',
        sessionId: 'pane-1',
        progress: { percent: 55, phase: 'working' },
        at: '2026-12-02T03:00:00Z',
      },
      'host-1',
    );
    expect(mdSpec.contentLine).toBe('분석 결과 runtime.ts의 live_progress_sync()와 PR #42 확인');
    expect(mdSpec.contentLine).not.toContain('##');
    expect(mdSpec.contentLine).not.toContain('**');
    expect(mdSpec.contentLine).not.toContain('`');
    expect(mdSpec.contentLine).not.toContain('https://');

    // Preserves CLI flags (`-p`) and snake_case identifiers cleanly.
    const cliSpec = buildLiveProgressSpec(
      {
        v: 1,
        id: 'progress:pane-1:1:2',
        kind: 'progress',
        hostId: 'h1',
        hostName: 'Mac Studio',
        workspace: 'mightycode',
        title: 'Push UX',
        summary: 'cargo test -p mighty-remote --test push_live_progress',
        sessionId: 'pane-1',
        progress: { percent: 80, phase: 'verifying' },
        at: '2026-12-02T03:00:10Z',
      },
      'host-1',
    );
    expect(cliSpec.contentLine).toBe('cargo test -p mighty-remote --test push_live_progress');

    // When `label` equals `contentLine` (todo step row), stageCaption shows localized phase info instead of repeating text.
    const session = makeSession();
    const detail = {
      protocol: 1,
      revision: 3,
      session,
      entries: [],
      permissions: [],
      queued: [],
      mighty: {
        style: 'cli',
        runs: [
          {
            id: 'r1',
            input: 'test',
            status: 'running',
            blocks: [],
            progress: {
              title: 'Progress',
              heading: 'Req 1',
              request: 'test',
              stateWord: 'running',
              status: 'running',
              running: true,
              hidden: 0,
              rows: [
                { index: 0, text: 'Design', state: 'done' },
                { index: 1, text: 'Run jest test suite', state: 'current' },
                { index: 2, text: 'Commit', state: 'pending' },
              ],
            },
          },
        ],
      },
    } as unknown as MobileSessionDetail;
    const stepSpec = buildLiveProgressFromSession(
      'host-1',
      { hostName: 'Mac Studio', workspaces: [{ id: 'ws-1', name: 'app', path: '/app' }] },
      session,
      detail,
    );
    expect(stepSpec).not.toBeNull();
    expect(stepSpec!.contentLine).toBe('Run jest test suite');
    expect(stepSpec!.stageCaption).not.toContain('Run jest test suite');
    expect(stepSpec!.stageCaption).toContain(t('phone.push.phase.verifying'));
    expect(stepSpec!.stageCaption).toContain('2/3');
  });
});
