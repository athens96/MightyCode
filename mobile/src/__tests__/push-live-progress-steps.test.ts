import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

jest.mock('react-native-notify-kit', () => ({
  __esModule: true,
  default: {
    createChannel: jest.fn(async () => 'channel'),
    displayNotification: jest.fn(async () => 'shown'),
    cancelNotification: jest.fn(async () => undefined),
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

import { utf8Encode } from '@/api/relay/crypto';
import type { MobileSessionDetail, MobileSessionSummary, MobileState } from '@/api/types';
import {
  buildLiveProgressFromSession,
  resolveSteps,
  buildLiveProgressSpec,
  buildSettledProgressSpec,
  buildTrack,
  inferPhaseFromText,
  liveProgressSignature,
  toNativeLiveProgressPayload,
} from '@/lib/push/live-progress';
import { parseAnyPushMessage, parsePushProgress, type LivePushMessage, type PushMessage } from '@/lib/push/message';
import {
  MAX_STEPS_CODE,
  MAX_VISIBLE_STEPS,
  parseStepsCode,
  STEP_PATTERN_SOURCES,
  stepKindFromText,
  stepsCode,
  windowSteps,
  type ProgressStep,
} from '@/lib/push/steps';

const states = (steps: readonly ProgressStep[]) => steps.map((s) => s.state);
const kinds = (steps: readonly ProgressStep[]) => steps.map((s) => s.kind);
/** `count` steps with the one at `current` in progress. */
const plan = (count: number, current: number): ProgressStep[] =>
  Array.from({ length: count }, (_, i) => ({ kind: 'work', state: i < current ? 'done' : i === current ? 'current' : 'pending' }));

const livePush = (progress: LivePushMessage['progress']): LivePushMessage => ({
  v: 1,
  id: 'progress:pane-1:1:1',
  kind: 'progress',
  hostId: 'host-1',
  hostName: 'Mac',
  workspace: 'demo',
  title: 'Claude 1',
  summary: '',
  sessionId: 'pane-1',
  progress,
  at: '2026-12-08T00:00:00Z',
});

describe('the steps code', () => {
  it('reads kind and state from one character per step', () => {
    const steps = parseStepsCode('awvfAWVF1234')!;
    expect(kinds(steps)).toEqual([
      'analyze', 'work', 'verify', 'finish',
      'analyze', 'work', 'verify', 'finish',
      'analyze', 'work', 'verify', 'finish',
    ]);
    expect(states(steps)).toEqual([...Array(4).fill('done'), ...Array(4).fill('current'), ...Array(4).fill('pending')]);
    expect(stepsCode(steps)).toBe('awvfAWVF1234');
  });

  it('reads an unknown character as a pending work step and refuses what is not a code', () => {
    expect(parseStepsCode('aX?')).toEqual([
      { kind: 'analyze', state: 'done' },
      { kind: 'work', state: 'pending' },
      { kind: 'work', state: 'pending' },
    ]);
    expect(parseStepsCode('')).toBeUndefined();
    expect(parseStepsCode(42)).toBeUndefined();
    expect(parseStepsCode(['a'])).toBeUndefined();
    expect(parseStepsCode('a'.repeat(MAX_STEPS_CODE + 1))).toBeUndefined();
    expect(parseStepsCode('a'.repeat(MAX_STEPS_CODE))).toHaveLength(MAX_STEPS_CODE);
  });

  it('is taken from a progress push only with a matching count, and a bad code never drops the push', () => {
    const base = { percent: 40, phase: 'working', step: 2, total: 3 };
    expect(parsePushProgress({ ...base, steps: 'aW4' })?.steps).toEqual([
      { kind: 'analyze', state: 'done' },
      { kind: 'work', state: 'current' },
      { kind: 'finish', state: 'pending' },
    ]);
    expect(parsePushProgress({ ...base, steps: 'aW' })).toEqual(expect.objectContaining({ step: 2, total: 3 }));
    expect(parsePushProgress({ ...base, steps: 'aW' })?.steps).toBeUndefined();
    expect(parsePushProgress({ ...base, steps: 7 })?.steps).toBeUndefined();
    expect(parsePushProgress({ percent: 40, phase: 'working', steps: 'aW4' })?.steps).toBeUndefined();

    const message = parseAnyPushMessage(utf8Encode(JSON.stringify(livePush({ ...base, steps: 'aW4' } as never))));
    expect(message?.kind).toBe('progress');
    expect(message && 'progress' in message ? stepsCode(message.progress!.steps!) : '').toBe('aW4');
  });

  it('keeps its keyword patterns byte for byte the same as the host', () => {
    const rust = readFileSync(
      resolve(__dirname, '../../../native/tauri/crates/mighty-remote/src/push/steps.rs'),
      'utf8',
    );
    for (const [name, source] of Object.entries(STEP_PATTERN_SOURCES)) {
      const found = new RegExp(`const ${name}: &str = r"([^"]*)";`).exec(rust);
      expect(found?.[1]).toBe(source);
    }
  });
});

describe('a step kind from its text', () => {
  it.each([
    // Korean: the verb comes last.
    ['코드베이스 조사', 'analyze'],
    ['MC 일감 만들고 코드 확인', 'analyze'],
    ['알림 렌더러 구현', 'work'],
    ['코드 확인 후 수정', 'work'],
    ['단위 테스트 실행', 'verify'],
    ['main에 병합', 'finish'],
    ['일감 갱신', 'finish'],
    ['구현', 'work'],
    ['리뷰', 'verify'],
    ['코드 검토', 'verify'],
    ['로그 살펴보고', 'analyze'],
    ['테스트 돌려보고', 'verify'],
    ['빌드 확인', 'verify'],
    ['테스트 확인', 'verify'],
    ['동작 확인', 'verify'],
    ['결과 보고', 'finish'],
    ['작업 보고', 'finish'],
    ['코드 정리', 'finish'],
    ['요구사항 정리', 'work'],
    // English: the verb comes first.
    ['Investigate the failing build', 'analyze'],
    ['Implement the step window', 'work'],
    ['Fix the release build', 'work'],
    ['Run cargo test', 'verify'],
    ['Review the diff', 'verify'],
    ['Commit the change', 'finish'],
    // Japanese.
    ['既存コードを調査', 'analyze'],
    ['通知を実装する', 'work'],
    ['テストを実行', 'verify'],
    ['変更をコミット', 'finish'],
    // Chinese.
    ['分析现有代码', 'analyze'],
    ['修复登录错误', 'work'],
    ['运行测试', 'verify'],
    ['提交更改', 'finish'],
    // Nothing to go on.
    ['MC-275', 'work'],
    ['', 'work'],
  ])('%s is %s', (text, kind) => {
    expect(stepKindFromText(text)).toBe(kind);
  });

  it('gives a compound step its latest kind', () => {
    expect(stepKindFromText('검사·커밋·맥 빌드 설치 대기')).toBe('finish');
    expect(stepKindFromText('Run checks, commit, and wait for the Mac build')).toBe('finish');
    expect(stepKindFromText('Read the code and implement the window')).toBe('work');
    expect(stepKindFromText('Edit src/lib/push/steps.ts')).toBe('work');
    expect(stepKindFromText('Add push notifications')).toBe('work');
    expect(stepKindFromText('Show the latest result')).toBe('work');
  });

  it('leaves a summary or preview alone at working, as on main', () => {
    expect(inferPhaseFromText('Review the diff')).toBe('working');
    expect(inferPhaseFromText('응답 마무리 중')).toBe('working');
    expect(inferPhaseFromText('cat release/notes.md')).toBe('working');
    expect(inferPhaseFromText('코드베이스 조사')).toBe('working');
  });
});

describe('the step window', () => {
  it('shows every step of a short plan', () => {
    const w = windowSteps(plan(3, 1));
    expect(w.steps).toHaveLength(3);
    expect([w.hiddenBefore, w.hiddenAfter, w.focus]).toEqual([0, 0, 1]);
  });

  it('keeps the current step in view at the start, the middle and the end', () => {
    const start = windowSteps(plan(12, 0));
    expect([start.hiddenBefore, start.hiddenAfter, start.focus]).toEqual([0, 7, 0]);
    const second = windowSteps(plan(12, 1));
    expect([second.hiddenBefore, second.hiddenAfter, second.focus]).toEqual([0, 7, 1]);
    const middle = windowSteps(plan(12, 6));
    expect([middle.hiddenBefore, middle.hiddenAfter, middle.focus]).toEqual([4, 3, 2]);
    expect(states(middle.steps)).toEqual(['done', 'done', 'current', 'pending', 'pending']);
    const end = windowSteps(plan(12, 11));
    expect([end.hiddenBefore, end.hiddenAfter, end.focus]).toEqual([7, 0, 4]);
    for (const w of [start, second, middle, end]) expect(w.steps).toHaveLength(MAX_VISIBLE_STEPS);
  });

  it('follows the first pending step when none is in progress, and the last when all are done', () => {
    const steps: ProgressStep[] = plan(9, 9).map((s, i) => (i >= 5 ? { ...s, state: 'pending' } : s));
    expect(windowSteps(steps).focus + windowSteps(steps).hiddenBefore).toBe(5);
    const allDone = windowSteps(plan(9, 9));
    expect([allDone.hiddenBefore, allDone.hiddenAfter, allDone.focus]).toEqual([4, 0, 4]);
  });
});

describe('the track', () => {
  it('draws one plain bar when there are no steps: no four-stage arc', () => {
    for (const phase of ['starting', 'analyzing', 'working', 'verifying', 'waiting', 'finishing', 'failed', 'stopped'] as const) {
      const track = buildTrack(phase, 55);
      expect(track.segments).toHaveLength(1);
      expect(track.segments[0]!.weight).toBe(100);
      expect(track.milestones.map((m) => m.position)).toEqual([0, 100]);
      expect(track.steps).toEqual([]);
      expect([track.hiddenBefore, track.hiddenAfter, track.trackPercent]).toEqual([0, 0, 55]);
    }
    expect(buildTrack('completed', 40).trackPercent).toBe(100);
  });

  it('has one segment per step, as many as the plan has', () => {
    for (let total = 1; total <= 5; total += 1) {
      const track = buildTrack('working', 50, 1, total);
      expect(track.segments).toHaveLength(total);
      expect(track.segments.reduce((sum, s) => sum + s.weight, 0)).toBe(100);
      expect(track.milestones).toHaveLength(total + 1);
    }
    expect(buildTrack('working', 50, 2, 3).segments).toHaveLength(3);
  });

  it('shows five steps of a long plan with the rest counted at the ends, and the marker on the current one', () => {
    const track = buildTrack('working', 58, 7, 12);
    expect(track.steps).toHaveLength(5);
    expect([track.hiddenBefore, track.hiddenAfter]).toEqual([4, 3]);
    expect(states(track.steps)).toEqual(['done', 'done', 'current', 'pending', 'pending']);
    expect(track.trackPercent).toBe(50);
    expect(track.milestones.map((m) => m.position)).toEqual([0, 20, 40, 60, 80, 100]);
    expect(track.milestones.map((m) => m.reached)).toEqual([true, true, true, false, false, false]);
    expect(track.milestones.findIndex((m) => m.current)).toBe(2);
  });

  it('colours done steps by kind, the current one by phase and pending ones grey', () => {
    const track = buildTrack('waiting', 50, 3, 4, parseStepsCode('avF4'));
    expect(track.segments.map((s) => s.color)).toEqual(['#4B7BF5', '#0A7480', '#FFA81F', '#DDE1E9']);
    expect(buildTrack('completed', 100, 3, 4, parseStepsCode('avF4')).segments.every((s) => s.color === '#08804A')).toBe(true);
  });
});

describe('cards with steps', () => {
  it('draws the host steps of a push, with the real count in the readout', () => {
    const code = 'aawwwwWvvvf4';
    const spec = buildLiveProgressSpec(livePush({ percent: 58, phase: 'working', step: 7, total: 12, steps: parseStepsCode(code) }), 'pair-a');
    expect(spec.progressText).toBe('7/12');
    expect(spec.percent).toBe(58);
    expect(stepsCode(spec.steps)).toBe('wwWvv');
    expect([spec.hiddenBefore, spec.hiddenAfter, spec.trackPercent]).toEqual([4, 3, 50]);

    const payload = toNativeLiveProgressPayload(spec);
    expect(payload.percent).toBe(58);
    expect(payload.trackPercent).toBe(50);
    expect(payload.steps).toEqual(spec.steps);
    expect([payload.hiddenBefore, payload.hiddenAfter]).toEqual([4, 3]);
    expect(payload.segments).toHaveLength(5);
  });

  it('still draws a push without steps from its count (an older host)', () => {
    const spec = buildLiveProgressSpec(livePush({ percent: 40, phase: 'verifying', step: 2, total: 4 }), 'pair-a');
    expect(kinds(spec.steps)).toEqual(['work', 'verify', 'work', 'work']);
    expect(states(spec.steps)).toEqual(['done', 'current', 'pending', 'pending']);
    expect(spec.segments).toHaveLength(4);
    const bare = buildLiveProgressSpec(livePush({ percent: 40, phase: 'working' }), 'pair-a');
    expect(bare.steps).toEqual([]);
    expect(bare.segments).toHaveLength(1);
    expect(toNativeLiveProgressPayload(bare).trackPercent).toBe(40);
  });

  it('keeps the steps when a settled push brings progress without a count', () => {
    const previous = { percent: 40, step: 2, total: 3, steps: parseStepsCode('aV4') };
    const failed: PushMessage = {
      v: 1,
      id: 'run:pane-1:1:failed',
      kind: 'failed',
      hostId: 'host-1',
      hostName: 'Mac',
      workspace: 'demo',
      title: 'Claude 1',
      summary: 'tests failed',
      sessionId: 'pane-1',
      progress: { percent: 40, phase: 'failed' },
      at: '2026-12-08T00:00:00Z',
    };
    const spec = buildSettledProgressSpec(failed, 'pair-a', previous);
    expect(kinds(spec.steps)).toEqual(['analyze', 'verify', 'finish']);
    expect(spec.progressText).toBe('2/3');
    // A count of its own brings its own steps (none here: kinds from the count).
    const counted = buildSettledProgressSpec({ ...failed, progress: { percent: 40, phase: 'failed', step: 1, total: 2 } }, 'pair-a', previous);
    expect(counted.steps).toHaveLength(2);
  });

  it('keeps the steps on a waiting card and marks them all done on a completed one', () => {
    const previous = { percent: 40, step: 2, total: 3, steps: parseStepsCode('aW4') };
    const permission: PushMessage = {
      v: 1,
      id: 'request:run-1:req-1',
      kind: 'permission',
      hostId: 'host-1',
      hostName: 'Mac',
      workspace: 'demo',
      title: 'Claude 1',
      summary: 'npm test',
      sessionId: 'pane-1',
      permission: { requestId: 'req-1', runId: 'run-1', buttons: 'claude' },
      at: '2026-12-08T00:00:00Z',
    };
    const waiting = buildSettledProgressSpec(permission, 'pair-a', previous);
    expect(waiting.phase).toBe('waiting');
    expect(stepsCode(waiting.steps)).toBe('aW4');
    const { permission: _, ...rest } = permission;
    const done = buildSettledProgressSpec({ ...rest, id: 'run:pane-1:1:completed', kind: 'completed' }, 'pair-a', previous);
    expect(stepsCode(done.steps)).toBe('awf');
    expect(done.trackPercent).toBe(100);
  });

  it('changes its signature when only the steps change', () => {
    const a = buildLiveProgressSpec(livePush({ percent: 40, phase: 'working', step: 2, total: 3, steps: parseStepsCode('aW4') }), 'p');
    const b = buildLiveProgressSpec(livePush({ percent: 40, phase: 'working', step: 2, total: 3, steps: parseStepsCode('aWf') }), 'p');
    expect(liveProgressSignature(a)).not.toBe(liveProgressSignature(b));
  });

  it('reads the steps of the host progress panel, whose rows are a window of the plan', () => {
    const session = {
      id: 'pane-9',
      workspaceId: 'ws-1',
      title: 'MC-275',
      kind: 'claude',
      provider: 'claude',
      model: 'opus',
      status: 'running',
      revision: 4,
      updatedAt: '2026-12-08T00:00:00Z',
      pendingPermissions: 0,
      pendingQuestions: 0,
      queued: 0,
      terminal: false,
    } as MobileSessionSummary;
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
            input: 'MC-275',
            status: 'running',
            blocks: [],
            progress: {
              title: 'Progress',
              heading: 'Req 1',
              request: 'MC-275',
              stateWord: 'running',
              status: 'running',
              running: true,
              // Ten steps; the panel shows the fourth to the eighth.
              hidden: 5,
              rows: [
                { index: 3, text: '4. 코드베이스 조사', state: 'done' },
                { index: 4, text: '5. 렌더러 구현', state: 'done' },
                { index: 5, text: '6. 단위 테스트 실행', state: 'current' },
                { index: 6, text: '7. 검사·커밋·맥 빌드 설치 대기', state: 'pending' },
                { index: 7, text: '8. 일감 갱신', state: 'pending' },
              ],
            },
          },
        ],
      },
    } as unknown as MobileSessionDetail;
    const spec = buildLiveProgressFromSession('host-1', panelState, session, detail)!;
    expect(spec.step).toBe(6);
    expect(spec.total).toBe(10);
    expect(spec.progressText).toBe('6/10');
    expect(spec.phase).toBe('verifying');
    expect(stepsCode(spec.steps)).toBe('awV44');
    expect([spec.hiddenBefore, spec.hiddenAfter]).toEqual([3, 2]);
    const huge = JSON.parse(JSON.stringify(detail).replace('"hidden":5', '"hidden":5000000'));
    const large = buildLiveProgressFromSession('host-1', panelState, session, huge)!;
    expect(large.total).toBe(5000005);
    expect(large.step).toBe(6);
  });

  it('takes the phase from the step in progress, never from the activity or preview alone', () => {
    const withRows = (current: string) =>
      buildLiveProgressFromSession('host-1', panelState, panelSession, panelDetail([
        { index: 0, text: '1. 앞 단계', state: 'done' },
        { index: 1, text: `2. ${current}`, state: 'current' },
      ]))!;
    expect(withRows('코드베이스 조사').phase).toBe('analyzing');
    expect(withRows('검사·커밋·맥 빌드 설치 대기').phase).toBe('finishing');
    expect(withRows('알림 렌더러 구현').phase).toBe('working');
    // "3. 빌드 확인" without its number is a check, as the host reads the same words.
    expect(stepsCode(withRows('빌드 확인').steps)).toBe('wV');

    const noRows = (preview: string) =>
      buildLiveProgressFromSession('host-1', panelState, { ...panelSession, preview: { text: preview } } as MobileSessionSummary, {
        ...panelDetail([]),
        mighty: undefined,
        entries: [{ kind: 'assistant', activity: { summary: preview } }],
      } as unknown as MobileSessionDetail)!;
    expect(noRows('Review the diff').phase).toBe('working');
    expect(noRows('응답 마무리 중').phase).toBe('working');
    expect(noRows('cat release/notes.md').phase).toBe('working');
  });
});

const panelState: Pick<MobileState, 'hostName' | 'workspaces'> = {
  hostName: 'Studio',
  workspaces: [{ id: 'ws-1', name: 'app', path: '/app' }],
};
const panelSession = {
  id: 'pane-9',
  workspaceId: 'ws-1',
  title: 'MC-275',
  kind: 'claude',
  provider: 'claude',
  model: 'opus',
  status: 'running',
  revision: 4,
  updatedAt: '2026-12-08T00:00:00Z',
  pendingPermissions: 0,
  pendingQuestions: 0,
  queued: 0,
  terminal: false,
} as MobileSessionSummary;
function panelDetail(rows: Array<{ index: number; text: string; state: string }>): MobileSessionDetail {
  return {
    protocol: 1,
    revision: 4,
    session: panelSession,
    entries: [],
    permissions: [],
    queued: [],
    mighty: {
      style: 'cli',
      runs: [
        {
          id: 'run-1',
          input: 'MC-275',
          status: 'running',
          blocks: [],
          progress: {
            title: 'Progress',
            heading: 'Req 1',
            request: 'MC-275',
            stateWord: 'running',
            status: 'running',
            running: true,
            hidden: 0,
            rows,
          },
        },
      ],
    },
  } as unknown as MobileSessionDetail;
}

describe('the Android module', () => {
  const dir = resolve(__dirname, '../../modules/live-progress/android/src/main/java/dev/mightycode/liveprogress');
  const read = (name: string) => readFileSync(resolve(dir, name), 'utf8');

  it('draws one plain segment per step from the step code, and an older payload still draws its segments', () => {
    const card = read('LiveCard.kt');
    expect(card).toContain('int("trackPercent", 0, 100, percent)');
    // MC-312: the Live Update no longer reads the shown-step window or its hidden counts.
    expect(card).not.toContain('list("steps")');
    expect(card).not.toContain('int("hiddenBefore"');
    const notifier = read('LiveCardNotifier.kt');
    expect(notifier).toContain('private fun segmentsOf(card: LiveCard): List<TrackSegment>');
    expect(notifier).toContain('if (steps == 0) return card.segments');
  });

  it('shows the task as the Live Update title and its state under it (MC-312)', () => {
    const notifier = read('LiveCardNotifier.kt');
    expect(notifier).toContain('title = card.title.ifBlank { ringedTitle(card) }');
    expect(notifier).toContain('content = stateLine(card, note)');
    // The custom card's header: the task first, its state under it.
    expect(notifier).toContain('views.setTextViewText(R.id.mighty_live_step_title, card.title.ifBlank { ringedTitle(card) })');
    expect(notifier).not.toContain('setUsesChronometer');
  });

  it('posts one digest Live Update while two cards or more run or wait, and promotes a card only when it is alone (MC-312)', () => {
    const notifier = read('LiveCardNotifier.kt');
    expect(notifier).toContain('if (candidates.size != 1) return null');
    expect(notifier).toContain('digestFor(live, shown?.getString(EXTRA_DIGEST_LEAD))');
    // The digest is never in a card's group, and cancelAll and the card scan know its tag.
    expect(notifier).toContain('groupId = DIGEST_GROUP');
    expect(notifier).toContain('active.tag == DIGEST_TAG');
    // Every change of the cards goes through `arrange`, which posts it.
    expect(notifier.match(/postDigest\(context, cards, boarded\)/g)?.length).toBe(1);
    // Its chip counts the tasks, or the ones waiting on the user.
    expect(notifier).toContain('texts.digestChipAttention');
    expect(notifier).toContain('texts.digestChip.ifBlank');
  });

  it('draws no tracker glyph and no "+N" end icons on the Android 16 track', () => {
    expect(read('ProgressTrackRenderer.kt')).not.toContain('drawKindGlyph');
    const compat = read('ProgressStyleCompat.kt');
    for (const method of ['setProgressTrackerIcon', 'setProgressStartIcon', 'setProgressEndIcon']) {
      expect(compat).not.toContain(method);
    }
  });
});

it('keeps failed step kinds distinct from pending and current', () => {
  const steps = parseStepsCode('5678')!;
  expect(steps.map(s => s.state)).toEqual(Array(4).fill('failed'));
  expect(stepsCode(steps)).toBe('5678');
});

test('large counted plans keep their proportional position', () => {
  const plan = resolveSteps('working', 2000, 5000);
  expect(plan).toHaveLength(1000);
  expect(plan.findIndex((s) => s.state === 'current') + 1).toBe(400);
});

test('MC-350: a plan over 1000 steps keeps its failed rows on the scaled card', () => {
  const detail = panelDetail([
    { index: 1990, text: '1991. 빌드', state: 'done' },
    { index: 1991, text: '1992. 테스트 실행', state: 'failed' },
    { index: 1992, text: '1993. 다시 고치기', state: 'current' },
    { index: 1993, text: '1994. 커밋', state: 'pending' },
  ]);
  (detail.mighty!.runs[0]!.progress as { hidden: number }).hidden = 4996;
  const spec = buildLiveProgressFromSession('host-1', panelState, panelSession, detail)!;
  expect(spec.total).toBe(5000);
  // The card shows a window of the scaled 1000: the failed row sits right before the step in progress.
  const shown = spec.steps!;
  const failedAt = shown.findIndex((s) => s.state === 'failed');
  expect(failedAt).toBeGreaterThanOrEqual(0);
  expect(shown.filter((s) => s.state === 'failed')).toHaveLength(1);
  expect(shown.findIndex((s) => s.state === 'current')).toBe(failedAt + 1);
  expect((spec.hiddenBefore ?? 0) + failedAt + 1).toBe(Math.round((1992 / 4999) * 999));
});

function scaledDetail(rows: Array<{ index: number; text: string; state: string }>, hidden: number): MobileSessionDetail {
  const detail = panelDetail(rows);
  (detail.mighty!.runs[0]!.progress as { hidden: number }).hidden = hidden;
  return detail;
}

test('MC-350: on a scaled plan the failed row, the row in progress and the next keep their own words and states', () => {
  const rows = [
    { index: 499, text: '500. 빌드', state: 'done' },
    { index: 500, text: '501. 테스트 실행', state: 'failed' },
    { index: 501, text: '502. 다시 고치기', state: 'current' },
    { index: 502, text: '503. 커밋', state: 'pending' },
  ];
  for (const hidden of [997, 4996]) {
    const spec = buildLiveProgressFromSession('host-1', panelState, panelSession, scaledDetail(rows, hidden))!;
    expect(spec.stepRows).toEqual([
      { label: '테스트 실행', state: 'failed' },
      { label: '다시 고치기', state: 'current' },
      { label: '커밋', state: 'pending' },
    ]);
    expect(spec.stepTitle).toContain('다시 고치기');
  }
});

test('MC-350: a failed row right before the step in progress at 1001 steps keeps both', () => {
  const spec = buildLiveProgressFromSession('host-1', panelState, panelSession, scaledDetail([
    { index: 499, text: '500. 빌드', state: 'done' },
    { index: 500, text: '501. 테스트 실행', state: 'failed' },
    { index: 501, text: '502. 다시 고치기', state: 'current' },
  ], 998))!;
  expect(spec.steps!.some((s) => s.state === 'failed')).toBe(true);
  expect(spec.stepRows.find((r) => r.state === 'current')?.label).toContain('다시 고치기');
});

test('MC-350: the ring and the title count the plan, not its 1000 scaled cells', () => {
  const spec = buildLiveProgressFromSession('host-1', panelState, panelSession, scaledDetail([
    { index: 1999, text: '2000. 테스트 실행', state: 'current' },
    { index: 2000, text: '2001. 커밋', state: 'pending' },
  ], 4998))!;
  expect(spec.progressText).toBe('2000/5000');
  expect(spec.ringText).toBe('2000/5000');
  const edge = buildLiveProgressFromSession('host-1', panelState, panelSession, scaledDetail([
    { index: 10, text: '11. a', state: 'done' },
    { index: 11, text: '12. b', state: 'current' },
    { index: 12, text: '13. c', state: 'pending' },
  ], 998))!;
  expect(edge.ringText).toBe('12/1001');
});
