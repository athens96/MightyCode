import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { XML } from 'expo/config-plugins';

jest.mock('react-native-notify-kit', () => ({
  __esModule: true,
  default: {
    createChannel: jest.fn(async () => 'channel'),
    displayNotification: jest.fn(async () => 'shown'),
    cancelNotification: jest.fn(async () => undefined),
    getDisplayedNotifications: jest.fn(async () => []),
  },
  AndroidImportance: { MIN: 1, LOW: 2, DEFAULT: 3, HIGH: 4 },
  AndroidVisibility: { PRIVATE: 0, PUBLIC: 1, SECRET: -1 },
  EventType: { DISMISSED: 0, PRESS: 1, ACTION_PRESS: 2 },
}));
jest.mock('react-native', () => ({
  TurboModuleRegistry: { get: () => null },
  Platform: { OS: 'android', Version: 36 },
  AppState: { currentState: 'active', addEventListener: jest.fn(() => ({ remove: jest.fn() })) },
}));
jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));
jest.mock('@/lib/push/device-lock', () => ({ isDeviceLocked: jest.fn(() => false) }));
jest.mock('@/lib/push/host-lease', () => ({ loadedHosts: jest.fn(), withHostClient: jest.fn() }));
jest.mock('@/lib/push/live-progress-native', () => ({
  showNativeLiveOutcome: jest.fn(() => true),
  showNativeLiveProgress: jest.fn(() => true),
  isLiveProgressNativeSupported: jest.fn(() => true),
}));

import notifee from 'react-native-notify-kit';

import { ApiError } from '@/api/client';
import { utf8Encode } from '@/api/relay/crypto';
import type { MobileLoop, MobilePermission, MobileSessionDetail, MobileSessionSummary, MobileState } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';
import {
  LIVE_ACTION_TASK,
  liveOutcomeUpdate,
  parseLiveActionEvent,
  performLiveAction,
  runLiveCardAction,
  type LiveActionDeps,
  type LiveActionEvent,
} from '@/lib/push/live-actions';
import {
  buildLiveProgressFromLoop,
  buildLiveProgressFromSession,
  buildLiveProgressSpec,
  buildSettledProgressSpec,
  liveProgressSignature,
  MAX_BAR_STEPS,
  pushButtonsFor,
  toNativeLiveProgressPayload,
} from '@/lib/push/live-progress';
import { showNativeLiveOutcome } from '@/lib/push/live-progress-native';
import {
  parseAnyPushMessage,
  parsePushChanges,
  parsePushProgress,
  type LivePushMessage,
  type PushMessage,
} from '@/lib/push/message';
import { parseStepsCode } from '@/lib/push/steps';

const showOutcome = showNativeLiveOutcome as jest.Mock;

const live = (progress: LivePushMessage['progress'], summary = ''): LivePushMessage => ({
  v: 1,
  id: 'progress:pane-1:1',
  kind: 'progress',
  hostId: 'host-1',
  hostName: 'MacBook Pro',
  workspace: 'app',
  title: '로그인 화면 다크 모드 고치기',
  summary,
  sessionId: 'pane-1',
  progress,
  at: '2026-12-09T00:00:00Z',
});

const alert = (kind: PushMessage['kind'], extra: Partial<PushMessage> = {}): PushMessage => ({
  v: 1,
  id: `${kind}:pane-1:1`,
  kind,
  hostId: 'host-1',
  hostName: 'MacBook Pro',
  workspace: 'app',
  title: '로그인 화면 다크 모드 고치기',
  summary: '',
  sessionId: 'pane-1',
  at: '2026-12-09T00:00:00Z',
  ...extra,
});

/** The mockup's plan: 7 steps, the third in progress. */
const PLAN = ['코드 구조 파악', '원인 찾기', '스타일 고치기', '테스트 추가', '테스트 실행', '화면 확인', '커밋'];
const running = (from = 0, count = 5) =>
  live(
    {
      percent: 36,
      phase: 'working',
      step: 3,
      total: 7,
      steps: parseStepsCode('awW2322'),
      label: '스타일 고치기',
      labelsFrom: from,
      labels: PLAN.slice(from, from + count),
    },
    'theme.css 의 색 변수를 다크 모드용으로 나누는 중',
  );

beforeEach(() => {
  resetLanguage('ko');
  jest.clearAllMocks();
});

describe('the new wire data (MC-284)', () => {
  const base = { percent: 36, phase: 'working', step: 3, total: 7 };

  it('reads step names that fit the plan', () => {
    const p = parsePushProgress({ ...base, labelsFrom: 1, labels: ['원인 찾기', '', '테스트 추가'] });
    expect(p?.labelsFrom).toBe(1);
    expect(p?.labels).toEqual(['원인 찾기', '', '테스트 추가']);
  });

  it('leaves out names that do not fit, and never refuses the update for them', () => {
    const bad = [
      { labelsFrom: 5, labels: ['a', 'b', 'c'] }, // past the plan's end
      { labelsFrom: -1, labels: ['a'] },
      { labelsFrom: 0, labels: [] },
      { labelsFrom: 0, labels: ['a', 'b', 'c', 'd', 'e', 'f'] },
      { labelsFrom: 0, labels: ['x'.repeat(41)] },
      { labelsFrom: 0, labels: [7] },
      { labelsFrom: 0, labels: 'a' },
      { labels: ['a'] },
      { labelsFrom: 1.5, labels: ['a'] },
    ];
    for (const extra of bad) {
      const p = parsePushProgress({ ...base, ...extra });
      expect(p).toEqual(expect.objectContaining({ step: 3, total: 7 }));
      expect(p?.labels).toBeUndefined();
      expect(p?.labelsFrom).toBeUndefined();
    }
    // Without a count there is no plan to place them in.
    expect(parsePushProgress({ percent: 36, phase: 'working', labelsFrom: 0, labels: ['a'] })?.labels).toBeUndefined();
  });

  it('reads a result\'s changes, and ignores malformed ones without dropping the result', () => {
    expect(parsePushChanges({ count: 5, files: ['theme.css', 'Login.tsx', 'login.spec.ts'] })).toEqual({
      count: 5,
      files: ['theme.css', 'Login.tsx', 'login.spec.ts'],
    });
    for (const bad of [{ count: 0, files: [] }, { count: 10_000, files: [] }, { count: 2, files: ['a', 'b', 'c', 'd'] },
      { count: 2, files: ['x'.repeat(61)] }, { count: 2, files: [''] }, { count: 2 }, 'x', null]) {
      expect(parsePushChanges(bad)).toBeUndefined();
    }
    const withChanges = (changes: unknown, kind = 'completed') =>
      parseAnyPushMessage(utf8Encode(JSON.stringify({ ...alert(kind as PushMessage['kind']), changes })));
    expect((withChanges({ count: 3, files: ['a.ts'] }) as PushMessage).changes).toEqual({ count: 3, files: ['a.ts'] });
    expect(withChanges({ count: 'many' })).not.toBeNull();
    expect((withChanges({ count: 'many' }) as PushMessage).changes).toBeUndefined();
    // Only a result carries changes.
    expect((withChanges({ count: 3, files: [] }, 'question') as PushMessage).changes).toBeUndefined();
  });
});

describe('the running card (B + A)', () => {
  it('puts the step count in the title only for Android 16 Live Updates, which draw no ring', () => {
    const platform = (jest.requireMock('react-native') as { Platform: { OS: string; Version: number | string } }).Platform;
    try {
      platform.Version = 35;
      expect(buildLiveProgressSpec(running(), 'host-a').stepTitle).toBe('스타일 고치기');
      platform.OS = 'ios';
      platform.Version = '18.0';
      expect(buildLiveProgressSpec(running(), 'host-a').stepTitle).toBe('스타일 고치기');
    } finally {
      platform.OS = 'android';
      platform.Version = 36;
    }
    // A finished card names its outcome, with no count.
    const finished = running();
    finished.progress.phase = 'completed';
    expect(buildLiveProgressSpec(finished, 'host-a').stepTitle).toBe(t('phone.push.phase.completed'));
  });
  it('names the current step, the task, and lists one done step, the current one and the next two', () => {
    const spec = buildLiveProgressSpec(running(), 'host-a');
    expect(spec.stepTitle).toBe('3/7 · 스타일 고치기');
    expect(spec.title).toBe('로그인 화면 다크 모드 고치기');
    expect(spec.contentLine).toBe('theme.css 의 색 변수를 다크 모드용으로 나누는 중');
    expect(spec.stepRows).toEqual([
      { label: '원인 찾기', state: 'done' },
      { label: '스타일 고치기', state: 'current' },
      { label: '테스트 추가', state: 'pending' },
      { label: '테스트 실행', state: 'pending' },
    ]);
    expect(spec.stepRowsMore).toBe(2);
    expect(spec.ringText).toBe('3/7');
    expect(spec.ringPercent).toBe(36);
    expect(spec.bar).toBe('ddcpppp');
    expect(spec.shortCriticalText).toBe('3/7');
    expect(spec.actions.map((a) => a.id)).toEqual(['stop', 'open']);
    expect(spec.actions.map((a) => a.title)).toEqual(['멈추기', '열기']);
    expect(spec.target).toEqual({ storageId: 'host-a', sessionId: 'pane-1' });
    expect(spec.question).toBeUndefined();
  });

  it('leaves a step without a name out of the list instead of showing it blank', () => {
    const message = running();
    message.progress.labels = ['코드 구조 파악', '원인 찾기', '스타일 고치기', '', '테스트 실행'];
    const spec = buildLiveProgressSpec(message, 'host-a');
    expect(spec.stepRows.map((r) => r.label)).toEqual(['원인 찾기', '스타일 고치기', '테스트 실행']);
    expect(spec.stepRowsMore).toBe(2);
  });

  it('still reads well from a host that sends no names: the label, else the phase, and no list', () => {
    const withLabel = buildLiveProgressSpec(live({ percent: 36, phase: 'working', step: 3, total: 7, label: '3. 스타일 고치기' }), 'h');
    expect(withLabel.stepTitle).toBe('3/7 · 스타일 고치기');
    expect(withLabel.stepRows).toEqual([]);
    expect(withLabel.stepRowsMore).toBe(0);
    const bare = buildLiveProgressSpec(live({ percent: 58, phase: 'verifying', step: 2, total: 4 }), 'h');
    expect(bare.stepTitle).toBe(`2/4 · ${t('phone.push.phase.verifying')}`);
    expect(bare.ringText).toBe('2/4');
    const noPlan = buildLiveProgressSpec(live({ percent: 30, phase: 'analyzing', indeterminate: true }), 'h');
    expect(noPlan.ringText).toBe('⋯');
    expect(noPlan.bar).toBe('');
    expect(noPlan.stepTitle).toBe(t('phone.push.phase.analyzing'));
  });

  it('draws one plain bar for a plan too long to tell its segments apart', () => {
    const total = MAX_BAR_STEPS + 1;
    const spec = buildLiveProgressSpec(live({ percent: 40, phase: 'working', step: 10, total }), 'h');
    expect(spec.bar).toBe('');
    expect(spec.ringText).toBe(`10/${total}`);
    const fits = buildLiveProgressSpec(live({ percent: 40, phase: 'working', step: 10, total: MAX_BAR_STEPS }), 'h');
    expect(fits.bar).toHaveLength(MAX_BAR_STEPS);
  });

  it('gives the native card the new fields, the +N words and the module\'s own texts', () => {
    const payload = toNativeLiveProgressPayload(buildLiveProgressSpec(running(), 'host-a'));
    expect(payload.stepTitle).toBe('3/7 · 스타일 고치기');
    expect(payload.moreText).toBe('+2단계 더');
    expect(payload.actions).toEqual([{ id: 'stop', title: '멈추기' }, { id: 'open', title: '열기' }]);
    expect(payload.target).toEqual({ storageId: 'host-a', sessionId: 'pane-1', requestId: '', runId: '', buttons: '' });
    expect(payload.texts).toEqual({
      stopPrompt: '멈출까요?',
      stopConfirm: '멈추기',
      stopCancel: '취소',
      sending: '보내는 중…',
      failed: t('phone.push.outcome.failed'),
      // MC-306: the group summary's words, `{count}` left for the module.
      groupTasks: '작업 {count}개',
      groupAttention: '확인 필요 {count}',
      // MC-312: the digest Live Update's words.
      digestTitle: '작업 {count}개 진행 중',
      digestChip: '{count}개',
      digestChipAttention: '확인 {count}',
      // MC-569: the board's.
      boardWaiting: '답 필요 {count}',
      boardRunning: '진행 {count}',
      boardDone: '완료 {count}',
      boardFailed: '실패 {count}',
      boardMore: '외 {count}개',
    });
    // The payload carries ids, never a pairing's secrets.
    expect(JSON.stringify(payload)).not.toMatch(/token|pairingKey|secret/i);
  });

  it('shows the task name without Markdown heading marks (MC-312)', () => {
    const message = { ...running(), title: '# MC-292: **음성** 입력 2차' };
    expect(buildLiveProgressSpec(message, 'host-a').title).toBe('MC-292: 음성 입력 2차');
  });

  it('draws again when the step list or the buttons change', () => {
    const a = buildLiveProgressSpec(running(), 'h');
    const b = buildLiveProgressSpec(running(1, 5), 'h');
    expect(b.stepRows).toEqual(a.stepRows);
    const message = running();
    message.progress.labels = ['코드 구조 파악', '원인 파악', '스타일 고치기', '테스트 추가', '테스트 실행'];
    expect(liveProgressSignature(buildLiveProgressSpec(message, 'h'))).not.toBe(liveProgressSignature(a));
  });
});

describe('the settled and waiting cards (D)', () => {
  const previous = { percent: 36, step: 3, total: 7, steps: running().progress.steps, label: '스타일 고치기', labelsFrom: 0, labels: PLAN.slice(0, 5) };

  it('shows a completed run\'s result line, changed files and 결과 보기', () => {
    const spec = buildSettledProgressSpec(
      alert('completed', {
        summary: '색 변수를 라이트/다크로 나누고 로그인 테스트 3개를 추가했습니다.',
        changes: { count: 5, files: ['theme.css', 'Login.tsx', 'login.spec.ts'] },
      }),
      'host-a',
      previous,
    );
    expect(spec.stepTitle).toBe('완료 · 파일 5개 바뀜');
    expect(spec.resultLine).toBe('색 변수를 라이트/다크로 나누고 로그인 테스트 3개를 추가했습니다.');
    expect(spec.changedFiles).toEqual(['theme.css', 'Login.tsx', 'login.spec.ts']);
    expect(spec.changedMore).toBe(2);
    expect(spec.ringText).toBe('7/7');
    expect(spec.ringPercent).toBe(100);
    expect(spec.bar).toBe('ddddddd');
    expect(spec.actions).toEqual([{ id: 'result', title: '결과 보기' }, { id: 'next', title: '이어서 요청' }]);
  });

  it('names the failed step, marks it in the list and offers 다시 시도 and 열기', () => {
    const spec = buildSettledProgressSpec(
      alert('failed', { summary: 'login.spec.ts — 3개 중 1개 실패', progress: { percent: 70, phase: 'failed', step: 5, total: 7, label: '테스트 실행', labelsFrom: 3, labels: PLAN.slice(3, 7) } }),
      'host-a',
      previous,
    );
    expect(spec.stepTitle).toBe('5/7에서 멈췄어요 · 테스트 실행');
    expect(spec.stepRows).toEqual([
      { label: '테스트 추가', state: 'done' },
      { label: '테스트 실행', state: 'failed' },
      { label: '화면 확인', state: 'pending' },
      { label: '커밋', state: 'pending' },
    ]);
    expect(spec.resultLine).toBe('login.spec.ts — 3개 중 1개 실패');
    expect(spec.actions.map((a) => a.id)).toEqual(['retry', 'open']);
    expect(spec.changedFiles).toBeUndefined();
  });

  it('keeps the last update\'s step names for a result that brings none', () => {
    const spec = buildSettledProgressSpec(alert('failed'), 'host-a', previous);
    expect(spec.stepTitle).toBe('3/7에서 멈췄어요 · 스타일 고치기');
    expect(spec.stepRows.find((r) => r.state === 'failed')?.label).toBe('스타일 고치기');
  });

  it('asks the question with the answers the permission notification offers, and 열기', () => {
    const claude = buildSettledProgressSpec(
      alert('permission', { summary: '명령 실행: npm test -- login.spec.ts', permission: { requestId: 'req-1', runId: 'run-1', buttons: 'claude' } }),
      'host-a',
      previous,
    );
    expect(claude.phase).toBe('waiting');
    expect(claude.question).toBe('명령 실행: npm test -- login.spec.ts');
    expect(claude.actions.map((a) => a.id)).toEqual(['allow', 'deny', 'open']);
    expect(claude.target).toEqual({ storageId: 'host-a', sessionId: 'pane-1', requestId: 'req-1', runId: 'run-1', buttons: 'claude' });
    expect(claude.shortCriticalText).toBe(t('phone.push.chip.waiting'));

    const antigravity = buildSettledProgressSpec(
      alert('permission', { permission: { requestId: 'req-2', runId: 'run-2', buttons: 'antigravity' } }),
      'host-a',
      previous,
    );
    expect(antigravity.actions.map((a) => a.id)).toEqual(['once', 'always', 'deny', 'open']);

    const none = buildSettledProgressSpec(
      alert('permission', { permission: { requestId: 'req-3', runId: 'run-3', buttons: 'none' } }),
      'host-a',
      previous,
    );
    expect(none.actions.map((a) => a.id)).toEqual(['open']);
    // Which request it asks about, so the card goes when that one is answered; no buttons (MC-569).
    expect(none.target).toEqual({ storageId: 'host-a', sessionId: 'pane-1', requestId: 'req-3', runId: 'run-3' });

    const question = buildSettledProgressSpec(alert('question', { summary: '어느 쪽으로 할까요?' }), 'host-a', previous);
    expect(question.actions.map((a) => a.id)).toEqual(['open']);
    expect(question.question).toBe('어느 쪽으로 할까요?');
  });

  it('offers nothing to stop or retry on a bot or budget push', () => {
    const bot = buildSettledProgressSpec(alert('failed', { sessionId: 'bot-report' }), 'host-a');
    expect(bot.actions.map((a) => a.id)).toEqual(['open']);
    // The low-disk alert (GitHub #101) opens the cleanup screen; there is no pane called disk-cleanup to retry.
    const disk = buildSettledProgressSpec(alert('failed', { sessionId: 'disk-cleanup' }), 'host-a');
    expect(disk.actions.map((a) => a.id)).toEqual(['open']);
  });
});

describe('the foreground card from the host state', () => {
  const state: Pick<MobileState, 'hostName' | 'workspaces'> = { hostName: 'Studio', workspaces: [{ id: 'ws-1', name: 'app', path: '/app' }] };
  const session = {
    id: 'pane-9', workspaceId: 'ws-1', title: 'MC-285', kind: 'claude', provider: 'claude', model: 'opus', status: 'running',
    revision: 4, updatedAt: '2026-12-09T00:00:00Z', pendingPermissions: 0, pendingQuestions: 0, queued: 0, terminal: false,
  } as MobileSessionSummary;
  const detail = (permissions: MobilePermission[] = []) =>
    ({
      protocol: 1, revision: 4, session, entries: [], permissions, queued: [],
      mighty: {
        style: 'cli',
        runs: [{
          id: 'run-1', input: 'x', status: 'running', blocks: [],
          progress: {
            title: 'Progress', heading: 'Req 1', request: 'x', stateWord: 'running', status: 'running', running: true, hidden: 3,
            rows: [
              { index: 1, text: '2. 원인 찾기', state: 'done' },
              { index: 2, text: '3. 스타일 고치기', state: 'current' },
              { index: 3, text: '4. 테스트 추가', state: 'pending' },
              { index: 4, text: '5. 테스트 실행', state: 'pending' },
            ],
          },
        }],
      },
    }) as unknown as MobileSessionDetail;

  it('fills the same fields from the panel rows\' own words', () => {
    const spec = buildLiveProgressFromSession('host-a', state, session, detail())!;
    expect(spec.stepTitle).toBe('3/7 · 스타일 고치기');
    expect(spec.stepRows).toEqual([
      { label: '원인 찾기', state: 'done' },
      { label: '스타일 고치기', state: 'current' },
      { label: '테스트 추가', state: 'pending' },
      { label: '테스트 실행', state: 'pending' },
    ]);
    expect(spec.stepRowsMore).toBe(2);
    expect(spec.actions.map((a) => a.id)).toEqual(['stop', 'open']);
  });

  it('offers the answers for a pending permission it can answer, as a push would', () => {
    const permission = { id: 'req-9', runId: 'run-9', toolName: 'Bash', title: 'Bash', fields: [], summary: 'npm test', canAllow: true } as MobilePermission;
    const waiting = { ...session, pendingPermissions: 1, attention: { text: 'npm test 실행을 허용할까요?' } } as unknown as MobileSessionSummary;
    const spec = buildLiveProgressFromSession('host-a', state, waiting, detail([permission]))!;
    expect(spec.phase).toBe('waiting');
    expect(spec.question).toBe('npm test 실행을 허용할까요?');
    expect(spec.actions.map((a) => a.id)).toEqual(['allow', 'deny', 'open']);
    expect(spec.target).toEqual(expect.objectContaining({ requestId: 'req-9', runId: 'run-9', buttons: 'claude' }));
  });

  it('picks the buttons as the host does', () => {
    const base = { id: 'r', runId: 'u', toolName: 'Bash', title: '', fields: [], summary: '', canAllow: true } as MobilePermission;
    expect(pushButtonsFor(base)).toBe('claude');
    expect(pushButtonsFor({ ...base, canAllow: false })).toBe('none');
    expect(pushButtonsFor({ ...base, questionnaire: { questions: [] } })).toBe('none');
    expect(pushButtonsFor({ ...base, plan: '# plan' })).toBe('none');
    const agy = (onceOnly: boolean) =>
      ({ ...base, toolName: 'AntigravityPermission', antigravity: { actions: [{ kind: 'command', action: 'command', displayName: 'ls', rule: 'ls', onceOnly }] } }) as unknown as MobilePermission;
    expect(pushButtonsFor(agy(false))).toBe('antigravity');
    expect(pushButtonsFor(agy(true))).toBe('antigravityOnce');
  });

  it('gives a loop\'s card only 열기', () => {
    const loop = {
      id: 'loop-1', paneId: 'pane-3', workspaceId: 'ws-1', title: 'Loop', goal: 'g', state: 'running', phase: 'build',
      criteria: [], iterations: [], limits: { maxIterations: 0 }, progress: { step: '빌드 고치기' },
    } as unknown as MobileLoop;
    const spec = buildLiveProgressFromLoop('host-a', 'Studio', loop)!;
    expect(spec.actions.map((a) => a.id)).toEqual(['open']);
    expect(spec.stepTitle).toBe('빌드 고치기');
  });
});

describe('the buttons\' headless task', () => {
  const event = (action: string, extra: Partial<LiveActionEvent> = {}): LiveActionEvent => ({
    cardId: 'live:host-a:pane-1',
    tag: 'mighty-live',
    action: action as LiveActionEvent['action'],
    storageId: 'host-a',
    sessionId: 'pane-1',
    ...extra,
  });
  const deps = (overrides: Partial<LiveActionDeps> = {}): LiveActionDeps & Record<string, jest.Mock> =>
    ({
      isDeviceLocked: jest.fn(() => false),
      respond: jest.fn(async () => undefined),
      stillPending: jest.fn(async () => false),
      answer: jest.fn(async () => 'answered' as const),
      stop: jest.fn(async () => undefined),
      submit: jest.fn(async () => undefined),
      ...overrides,
    }) as LiveActionDeps & Record<string, jest.Mock>;
  const answer = { requestId: 'req-1', runId: 'run-1', buttons: 'claude' as const };

  it('is registered under the name the native service starts', async () => {
    const service = readFileSync(
      resolve(__dirname, '../../modules/live-progress/android/src/main/java/dev/mightycode/liveprogress/LiveProgressActionService.kt'),
      'utf8',
    );
    expect(service).toContain(`"${LIVE_ACTION_TASK}"`);
    const entry = readFileSync(resolve(__dirname, '../../index.js'), 'utf8');
    expect(entry).toContain('AppRegistry.registerHeadlessTask(LIVE_ACTION_TASK');
    const manifest = await XML.readXMLAsync({
      path: resolve(__dirname, '../../modules/live-progress/android/src/main/AndroidManifest.xml'),
    });
    const internal = (name: string) => expect.arrayContaining([expect.objectContaining({
      $: expect.objectContaining({ 'android:name': 'dev.mightycode.liveprogress.' + name, 'android:exported': 'false' }),
    })]);
    expect(manifest).toMatchObject({ manifest: { application: [{
      receiver: internal('LiveProgressActionReceiver'), service: internal('LiveProgressActionService'),
    }] } });
  });

  it('reads only a live card button\'s data', () => {
    expect(parseLiveActionEvent({ cardId: 'c', storageId: 's', sessionId: 'p', action: 'allow', requestId: 'r', runId: 'u', buttons: 'claude' }))
      .toEqual({ cardId: 'c', tag: 'mighty-live', storageId: 's', sessionId: 'p', action: 'allow', requestId: 'r', runId: 'u', buttons: 'claude' });
    // Empty extras (a card without a request) read as absent.
    expect(parseLiveActionEvent({ cardId: 'c', storageId: 's', sessionId: 'p', action: 'retry', requestId: '', buttons: '' }))
      .toEqual({ cardId: 'c', tag: 'mighty-live', storageId: 's', sessionId: 'p', action: 'retry' });
    expect(parseLiveActionEvent({ cardId: 'c', storageId: 's', sessionId: 'p', action: 'rm -rf' })).toBeNull();
    expect(parseLiveActionEvent({ storageId: 's', sessionId: 'p', action: 'allow' })).toBeNull();
    expect(parseLiveActionEvent(null)).toBeNull();
  });

  it('answers a permission through the same path as the notification\'s buttons', async () => {
    const d = deps();
    expect(await performLiveAction(d, event('allow', answer))).toBe('allowed');
    expect(d.respond).toHaveBeenCalledWith('host-a', 'pane-1', { requestId: 'req-1', runId: 'run-1', allow: true });
    expect(await performLiveAction(d, event('deny', answer))).toBe('denied');
    // A button the card never offered for that request sends nothing.
    expect(await performLiveAction(d, event('always', answer))).toBe('failed');
    expect(d.respond).toHaveBeenCalledTimes(2);
  });

  it('reads a 409 for a request gone from the host as already handled', async () => {
    const d = deps({ respond: jest.fn(async () => { throw new ApiError(409, 'gone'); }) });
    expect(await performLiveAction(d, event('allow', answer))).toBe('already');
    expect(d.stillPending).toHaveBeenCalledWith('host-a', 'pane-1', 'req-1', 'run-1');
  });

  it('stops on the confirmed 멈추기 and sends the retry prompt on 다시 시도', async () => {
    const d = deps();
    expect(await performLiveAction(d, event('stopConfirm'))).toBe('stopped');
    expect(d.stop).toHaveBeenCalledWith('host-a', 'pane-1');
    expect(await performLiveAction(d, event('retry'))).toBe('retrySent');
    expect(d.submit).toHaveBeenCalledWith('host-a', 'pane-1', '방금 실패한 작업을 다시 시도해 주세요.');
    expect(await performLiveAction(deps({ stop: jest.fn(async () => { throw new Error('offline'); }) }), event('stopConfirm'))).toBe('sendFailed');
  });

  it('sends nothing while the phone is locked', async () => {
    const d = deps({ isDeviceLocked: jest.fn(() => true) });
    for (const action of ['allow', 'stopConfirm', 'retry']) {
      expect(await performLiveAction(d, event(action, answer))).toBe('locked');
    }
    expect(d.respond).not.toHaveBeenCalled();
    expect(d.stop).not.toHaveBeenCalled();
    expect(d.submit).not.toHaveBeenCalled();
  });

  it('leaves 멈추기, 취소 and the openers to the card', async () => {
    const d = deps();
    for (const action of ['stop', 'stopCancel', 'open', 'result']) expect(await performLiveAction(d, event(action))).toBeNull();
    expect(d.stop).not.toHaveBeenCalled();
  });

  it('says what happened on the card, keeping the buttons only when locked', async () => {
    await runLiveCardAction(event('stopConfirm'), deps());
    expect(showOutcome).toHaveBeenLastCalledWith('live:host-a:pane-1', 'mighty-live', '멈췄습니다.', false, undefined);
    await runLiveCardAction(event('retry'), deps({ isDeviceLocked: jest.fn(() => true) }));
    expect(showOutcome).toHaveBeenLastCalledWith('live:host-a:pane-1', 'mighty-live', t('phone.push.outcome.locked'), true, undefined);
    await runLiveCardAction(event('retry'), deps({ submit: jest.fn(async () => { throw new Error('x'); }) }));
    expect(showOutcome).toHaveBeenLastCalledWith('live:host-a:pane-1', 'mighty-live', '보내지 못했습니다. 눌러서 여세요.', false, undefined);
    expect(liveOutcomeUpdate('retrySent').body).toBe(t('phone.push.outcome.retrySent'));
  });

  it('settles the permission notification about the same request, so neither keeps stale buttons', async () => {
    const attention = {
      id: 'h:permission:1',
      body: '허용할지 골라 주세요.',
      data: { storageId: 'host-a', sessionId: 'pane-1', kind: 'permission', requestId: 'req-1', runId: 'run-1', buttons: 'claude' },
      android: { channelId: 'attention', actions: [{ title: '허용', pressAction: { id: 'allow' } }] },
    };
    const other = { ...attention, id: 'h:permission:2', data: { ...attention.data, requestId: 'req-2' } };
    (notifee.getDisplayedNotifications as jest.Mock).mockResolvedValueOnce([{ notification: attention }, { notification: other }]);
    await runLiveCardAction(event('allow', answer), deps());
    expect(notifee.displayNotification).toHaveBeenCalledTimes(1);
    expect(notifee.displayNotification).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'h:permission:1', body: '허용함', android: expect.objectContaining({ actions: [] }) }),
    );
  });

  it('never throws, even when the host call itself blows up', async () => {
    await expect(runLiveCardAction(event('allow', answer), deps({ isDeviceLocked: () => { throw new Error('bridge'); } }))).resolves.toBeUndefined();
    expect(showOutcome).toHaveBeenLastCalledWith('live:host-a:pane-1', 'mighty-live', '보내지 못했습니다. 눌러서 여세요.', false, answer.requestId);
    await expect(runLiveCardAction({ nonsense: true })).resolves.toBeUndefined();
  });
});
