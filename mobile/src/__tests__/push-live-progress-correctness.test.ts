/**
 * Correctness (edge-case & error-handling) regression tests for Android live-progress notifications:
 * 1. `createLiveProgressSync` isolates per-card transport failures and preserves retry state.
 * 2. `showPush` cancels orphaned ongoing live notifications after a process restart (empty memory),
 *    and still delivers critical permission alerts when pausing the live card throws.
 * 3. `openNotification` routes loop fallback notifications to `/host/<id>/loop/<loopId>`, deduplicates
 *    repeated taps, and ignores empty identifiers.
 * 4. `buildLiveProgressFromSession` never bleeds an older completed run's progress/activity into a
 *    newly started turn, and step/total formatters handle non-finite or fractional values cleanly.
 */

jest.mock('@react-native-firebase/messaging', () => ({
  getMessaging: jest.fn(() => ({ name: 'messaging' })),
  getToken: jest.fn(async () => 'fcm-token-corr'),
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

import { chacha20poly1305 } from '@noble/ciphers/chacha';
import { toBase64Url, utf8Encode } from '@/api/relay/crypto';
import type { MobileSessionDetail, MobileSessionSummary, MobileState } from '@/api/types';
import {
  buildLiveProgressFromSession,
  buildMilestones,
  buildSegments,
  LIVE_NOTIFICATION_TAG,
  liveSlotId,
  progressReadoutFor,
  shortCriticalTextFor,
  stageCaptionFor,
} from '@/lib/push/live-progress';
import { createLiveProgressSync, type LiveSyncSnapshot } from '@/lib/push/live-sync';
import { PUSH_INFO, PUSH_VERSION, pushKey } from '@/lib/push/seal';

(globalThis as { fetch?: unknown }).fetch = jest.fn();

const HANDLE = 'h'.repeat(43);
const DEVICE_TOKEN = 't'.repeat(64);
const CLIENT_ID = 'client-corr-test';

function sealMessage(message: Record<string, unknown>, nonceByte = 0x55): string {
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

function makeRunningSession(id: string, updatedAt: string): MobileSessionSummary {
  return {
    id,
    workspaceId: 'ws-1',
    title: `Task ${id}`,
    kind: 'claude',
    provider: 'claude',
    model: 'sonnet',
    status: 'running',
    preview: { kind: 'assistant', text: `Working on ${id}` },
    pendingPermissions: 0,
    pendingQuestions: 0,
    revision: 1,
    queued: 0,
    terminal: false,
    updatedAt,
  };
}

describe('createLiveProgressSync error isolation and retry correctness', () => {
  it('continues processing remaining cards and retries failed show/cancel calls on next reconcile', async () => {
    let failShowA = true;
    let failCancelA = true;
    const shownCalls: string[] = [];
    const cancelledCalls: string[] = [];

    const sync = createLiveProgressSync({
      show: async (spec) => {
        shownCalls.push(spec.id);
        if (failShowA && spec.id === liveSlotId('h1', 'pane-a')) {
          throw new Error('transient notifee failure');
        }
      },
      cancel: async (id) => {
        cancelledCalls.push(id);
        if (failCancelA && id === liveSlotId('h1', 'pane-a')) {
          throw new Error('transient cancel failure');
        }
      },
    });

    const activeSnapshot: LiveSyncSnapshot = {
      hosts: [{ id: 'h1', name: 'Mac' }],
      states: {
        h1: {
          protocol: 1,
          revision: 1,
          hostName: 'Mac',
          workspaces: [{ id: 'ws-1', name: 'demo', path: '/demo' }],
          sessions: [
            makeRunningSession('pane-a', '2026-12-02T03:00:05Z'),
            makeRunningSession('pane-b', '2026-12-02T03:00:04Z'),
          ],
        },
      },
      details: {},
      loopsByHost: {},
      viewing: null,
      enabled: true,
      isWorkspaceMuted: () => false,
    };

    // Pass 1: pane-a throws, pane-b must still be shown; pane-a must NOT be marked shown.
    const r1 = await sync.reconcile(activeSnapshot);
    expect(r1).toEqual({ shown: 1, cancelled: 0 });
    expect(sync.activeIds()).toEqual([liveSlotId('h1', 'pane-b')]);

    // Pass 2: transient show error recovers; pane-a is retried while unchanged pane-b is skipped.
    failShowA = false;
    shownCalls.length = 0;
    const r2 = await sync.reconcile(activeSnapshot);
    expect(r2).toEqual({ shown: 1, cancelled: 0 });
    expect(shownCalls).toEqual([liveSlotId('h1', 'pane-a')]);
    expect(sync.activeIds().sort()).toEqual([liveSlotId('h1', 'pane-a'), liveSlotId('h1', 'pane-b')]);

    // Pass 3: both sessions end; pane-a cancel throws, pane-b still cancels, pane-a stays tracked for retry.
    const emptySnapshot: LiveSyncSnapshot = { ...activeSnapshot, states: {} };
    const r3 = await sync.reconcile(emptySnapshot);
    expect(r3).toEqual({ shown: 0, cancelled: 1 });
    expect(sync.activeIds()).toEqual([liveSlotId('h1', 'pane-a')]);

    // Pass 4: clearAll retries the stuck pane-a once cancel recovers.
    failCancelA = false;
    cancelledCalls.length = 0;
    const cleared = await sync.clearAll();
    expect(cleared).toBe(1);
    expect(cancelledCalls).toEqual([liveSlotId('h1', 'pane-a')]);
    expect(sync.activeIds()).toEqual([]);
  });
});

describe('createLiveProgressSync skips shell panes', () => {
  it('makes no card for a running shell pane (a dev server runs for days), only for the agent pane', async () => {
    const shown: string[] = [];
    const sync = createLiveProgressSync({ show: async (spec) => void shown.push(spec.id), cancel: async () => {} });
    const shell: MobileSessionSummary = { ...makeRunningSession('pane-shell', '2026-12-02T03:00:06Z'), kind: 'shell', title: '명령' };
    const r = await sync.reconcile({
      hosts: [{ id: 'h1', name: 'Mac' }],
      states: {
        h1: {
          protocol: 1,
          revision: 1,
          hostName: 'Mac',
          workspaces: [{ id: 'ws-1', name: 'demo', path: '/demo' }],
          sessions: [shell, makeRunningSession('pane-agent', '2026-12-02T03:00:05Z')],
        },
      },
      details: {},
      loopsByHost: {},
      viewing: null,
      enabled: true,
      isWorkspaceMuted: () => false,
    });
    expect(r).toEqual({ shown: 1, cancelled: 0 });
    expect(shown).toEqual([liveSlotId('h1', 'pane-agent')]);
  });
});

describe('runtime showPush and openNotification edge cases', () => {
  afterEach(() => {
    delete (globalThis as { expo?: unknown }).expo;
    const store = jest.requireMock('expo-secure-store') as { items: Map<string, string> };
    store.items.clear();
  });

  function setupHostState() {
    jest.resetModules();
    const store = jest.requireMock('expo-secure-store') as { items: Map<string, string> };
    store.items.clear();
    store.items.set(
      'mightyclaude.push.v1.host-1',
      JSON.stringify({ handle: HANDLE, secret: 's'.repeat(43), relayUrl: 'wss://relay.example', fcmToken: 'fcm' }),
    );
    const notifee = (
      jest.requireMock('react-native-notify-kit') as {
        default: { displayNotification: jest.Mock; createChannel: jest.Mock; cancelNotification: jest.Mock };
      }
    ).default;
    notifee.displayNotification.mockReset().mockResolvedValue('shown');
    notifee.createChannel.mockReset().mockResolvedValue('channel');
    notifee.cancelNotification.mockReset().mockResolvedValue(undefined);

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

    const runtime = require('@/lib/push/runtime') as typeof import('@/lib/push/runtime');
    return { runtime, notifee };
  }

  it('cancels orphaned ongoing live slot on completed and signin even after process restart with empty memory', async () => {
    const { runtime, notifee } = setupHostState();

    // No prior `progress` push in this fresh JS process (simulates Android killing background process mid-run).
    const doneEnv = sealMessage(
      {
        v: 1,
        id: 'run:pane-1:1:completed',
        kind: 'completed',
        hostId: 'host-1',
        hostName: 'Mac Studio',
        workspace: 'demo',
        title: 'Build',
        summary: 'Finished',
        sessionId: 'pane-1',
        at: '2026-12-02T03:05:00Z',
      },
      0x11,
    );
    await runtime.showPush({ data: { v: '1', h: HANDLE, p: doneEnv } });
    expect(notifee.cancelNotification).toHaveBeenCalledWith(liveSlotId('host-1', 'pane-1'), LIVE_NOTIFICATION_TAG);
    expect(notifee.displayNotification).toHaveBeenCalledTimes(1);

    const signinEnv = sealMessage(
      {
        v: 1,
        id: 'signin:pane-2:1',
        kind: 'signin',
        hostId: 'host-1',
        hostName: 'Mac Studio',
        workspace: 'demo',
        title: 'Auth',
        summary: '',
        sessionId: 'pane-2',
        at: '2026-12-02T03:06:00Z',
      },
      0x12,
    );
    await runtime.showPush({ data: { v: '1', h: HANDLE, p: signinEnv } });
    expect(notifee.cancelNotification).toHaveBeenCalledWith(liveSlotId('host-1', 'pane-2'), LIVE_NOTIFICATION_TAG);
  });

  it('still delivers critical permission alert if pausing the live progress card throws', async () => {
    const { runtime, notifee } = setupHostState();

    // First record an active live session via a progress push.
    const progressEnv = sealMessage(
      {
        v: 1,
        id: 'progress:pane-1:1:1',
        kind: 'progress',
        hostId: 'host-1',
        hostName: 'Mac Studio',
        workspace: 'demo',
        title: 'Deploy',
        summary: 'Editing config',
        sessionId: 'pane-1',
        progress: { percent: 45, phase: 'working' },
        at: '2026-12-02T03:01:00Z',
      },
      0x21,
    );
    await runtime.showPush({ data: { v: '1', h: HANDLE, p: progressEnv } });
    notifee.displayNotification.mockClear();

    // Next call (the amber live-progress pause) throws, but the interactive permission alert must still succeed.
    notifee.displayNotification
      .mockRejectedValueOnce(new Error('live slot update failed'))
      .mockResolvedValueOnce('permission-shown');

    const permEnv = sealMessage(
      {
        v: 1,
        id: 'request:u1:r1',
        kind: 'permission',
        hostId: 'host-1',
        hostName: 'Mac Studio',
        workspace: 'demo',
        title: 'Deploy',
        summary: 'Allow rm -rf build?',
        sessionId: 'pane-1',
        permission: { requestId: 'r1', runId: 'u1', buttons: 'claude' },
        at: '2026-12-02T03:02:00Z',
      },
      0x22,
    );
    await runtime.showPush({ data: { v: '1', h: HANDLE, p: permEnv } });

    expect(notifee.displayNotification).toHaveBeenCalledTimes(2);
    const secondPayload = notifee.displayNotification.mock.calls[1]?.[0] as { data?: Record<string, string> };
    expect(secondPayload.data?.['kind']).toBe('permission');
    expect(secondPayload.data?.['requestId']).toBe('r1');
  });

  it('openNotification routes loop fallback taps to loop screen, dedupes double-taps, and drops empty IDs', () => {
    const { runtime } = setupHostState();
    const opened: string[] = [];

    const loopFallback = {
      id: liveSlotId('host-1', 'loop:loop-7'),
      data: {
        storageId: 'host-1',
        sessionId: 'pane-loop',
        loopId: 'loop-7',
        kind: 'progress',
      },
    };
    runtime.openNotification(loopFallback, (p) => opened.push(p));
    // Immediate duplicate delivery (initial notification + foreground press event) must be deduplicated.
    runtime.openNotification(loopFallback, (p) => opened.push(p));
    expect(opened).toEqual(['/host/host-1/loop/loop-7']);

    // Empty storageId or empty sessionId (without loopId) must not navigate to broken paths.
    runtime.openNotification({ id: 'bad-1', data: { storageId: '', sessionId: 'pane-1', kind: 'progress' } }, (p) =>
      opened.push(p),
    );
    runtime.openNotification({ id: 'bad-2', data: { storageId: 'host-1', sessionId: '', kind: 'progress' } }, (p) =>
      opened.push(p),
    );
    expect(opened).toEqual(['/host/host-1/loop/loop-7']);
  });
});

describe('buildLiveProgressFromSession stale-turn and numeric edge cases', () => {
  it('ignores finished prior run progress and prior-turn activities when a new turn starts', () => {
    const state: Pick<MobileState, 'hostName' | 'workspaces'> = {
      hostName: 'Studio',
      workspaces: [{ id: 'ws-1', name: 'app', path: '/app' }],
    };
    const session = makeRunningSession('pane-multi', '2026-12-02T03:20:00Z');
    const detail = {
      protocol: 1,
      revision: 8,
      session,
      entries: [
        {
          id: 'e-old-act',
          kind: 'assistant',
          text: '',
          activity: { id: 'a-old', kind: 'tool', state: 'completed', summary: 'cargo test old turn' },
        },
        {
          id: 'e-new-user',
          kind: 'user',
          text: 'Now start a completely new task',
        },
      ],
      permissions: [],
      queued: [],
      mighty: {
        style: 'cli',
        runs: [
          {
            id: 'run-1-done',
            input: 'old turn',
            status: 'completed',
            blocks: [],
            progress: {
              title: 'Progress',
              heading: 'Req 1',
              request: 'old turn',
              stateWord: 'completed',
              status: 'completed',
              running: false,
              hidden: 0,
              rows: [
                { index: 0, text: 'Old step 1', state: 'done', startedAt: 1_700_000_000_000 },
                { index: 1, text: 'Old step 2', state: 'done' },
              ],
            },
          },
          {
            id: 'run-2-active',
            input: 'new turn',
            status: 'running',
            blocks: [],
          },
        ],
      },
    } as unknown as MobileSessionDetail;

    const spec = buildLiveProgressFromSession('host-1', state, session, detail);
    expect(spec).not.toBeNull();
    expect(spec!.step).toBeUndefined();
    expect(spec!.total).toBeUndefined();
    expect(spec!.percent).not.toBe(95);
    expect(spec!.startedAtMs).not.toBe(1_700_000_000_000);
    expect(spec!.contentLine).not.toContain('cargo test old turn');
  });

  it('guards NaN, Infinity, and fractional step/total values in readouts, chips, segments, and milestones', () => {
    expect(progressReadoutFor('working', 42, Number.NaN, 5)).toBe('42%');
    expect(progressReadoutFor('working', 42, 1, Number.POSITIVE_INFINITY)).toBe('42%');
    expect(shortCriticalTextFor('working', 42, Number.NaN, 5)).toBe('42%');
    expect(shortCriticalTextFor('working', 42, 1, Number.POSITIVE_INFINITY)).toBe('42%');
    expect(stageCaptionFor('working', 42, Number.NaN, 5, 'Building')).toBe('Building');

    const segs = buildSegments('working', 42, 2.4, 3.7);
    expect(segs.reduce((sum, seg) => sum + seg.weight, 0)).toBe(100);
    expect(buildMilestones('working', 42, 2.4, 3.7)).toHaveLength(4);
    expect(buildMilestones('working', 42, 1, Number.NaN)).toHaveLength(2);
  });
});
