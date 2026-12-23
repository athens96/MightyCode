// MC-274: the phone's loop screen says why a loop stopped in a sentence, with what to do.
import type { MobileLoop } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';
import { loopWhyStopped } from '@/lib/loop-stop';

function loopOf(over: Partial<MobileLoop>): MobileLoop {
  return {
    id: 'loop-1',
    paneId: 'pane-1',
    workspaceId: 'ws-1',
    title: 'MightyTrade',
    goal: 'g',
    state: 'failed',
    phase: 'done',
    criteria: [{ id: 'c2', text: 'Python 테스트', check: { kind: 'command', command: 'pytest', cwd: 'server' }, level: 'L2', status: 'failed' }],
    limits: { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 },
    iterations: [],
    guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
    costUsd: 0,
    ...over,
  } as MobileLoop;
}

describe('MC-274: why a loop stopped, on the phone', () => {
  beforeEach(() => resetLanguage('ko'));

  it('names the criterion that could not run and what to do', () => {
    const why = loopWhyStopped(
      loopOf({
        stopReason: 'criterionUnrunnable',
        stopDetail: {
          reason: 'criterionUnrunnable',
          phase: 'baseline',
          criteria: [{ id: 'c2', title: 'Python 테스트', command: 'pytest', cwd: 'server', exitCode: 127, cause: 'commandNotFound' }],
        },
      }),
      t,
    );
    expect(why?.sentences).toEqual(['Python 테스트 기준(pytest, server 폴더)을 실행할 수 없어 시작 전에 멈췄습니다: 명령을 찾지 못했습니다.']);
    expect(why?.fixes.length).toBe(4);
  });

  it('an older record without the detail still says why; a loop that passed says nothing', () => {
    expect(loopWhyStopped(loopOf({ stopReason: 'sameFailure' }), t)?.sentences[0]).toContain('Python 테스트 기준(pytest, server 폴더)');
    expect(loopWhyStopped(loopOf({ state: 'passed', stopReason: 'passed' }), t)).toBeNull();
  });
});

test('MC-527: a failure that came back names the turn it was seen in', () => {
  resetLanguage('ko');
  const loop = loopOf({ stopReason: 'sameFailure', stopDetail: { reason: 'sameFailure', phase: 'iteration', iteration: 3, returnedRound: 1 } });
  expect(loopWhyStopped(loop, t)?.sentences).toEqual(['1번째 반복의 실패가 다시 나타났습니다. 고칠 때마다 같은 실패들이 번갈아 되풀이돼 멈췄습니다.']);
});

test('a newer host reason keeps the stop card', () => {
  expect(loopWhyStopped(loopOf({ stopReason: 'futureReason' }), t)?.sentences).toEqual(['futureReason']);
});
