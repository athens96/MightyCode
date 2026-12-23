// MC-274: the why-it-stopped card names the criterion, its command and folder, what the tool said, and what to do.
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Bridge } from '../bridge/bridge';
import { devHost } from '../bridge/devHost';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { LoopWhyStopped } from './LoopWhyStopped';
import { whyStopped } from './stopDetail';
import type { LoopRecord } from './types';

const tKo = translator([ko]);
const tEn = translator([en, ko]);

function loopOf(over: Partial<LoopRecord>): LoopRecord {
  return {
    id: 'loop-1',
    paneId: 'pane-1',
    workspaceId: 'ws-1',
    title: 'MightyTrade',
    goal: 'Make the tests pass',
    state: 'failed',
    phase: 'done',
    criteria: [
      { id: 'c1', text: 'JS/TS 테스트가 모두 통과', check: { kind: 'command', command: 'npm test', cwd: 'client' }, level: 'L2', status: 'pending' },
      { id: 'c2', text: 'Python 테스트', check: { kind: 'command', command: 'pytest', cwd: 'server' }, level: 'L2', status: 'failed' },
    ],
    limits: { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 },
    iterations: [],
    guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
    costUsd: 0,
    startedAt: '2026-12-08T10:00:00Z',
    ...over,
  };
}

const unrunnable = loopOf({
  stopReason: 'criterionUnrunnable',
  stopDetail: {
    reason: 'criterionUnrunnable',
    phase: 'baseline',
    criteria: [{
      id: 'c2',
      title: 'Python 테스트',
      command: 'pytest',
      cwd: 'server',
      exitCode: 127,
      cause: 'commandNotFound',
      said: 'sh: pytest: command not found',
      output: 'collecting\nsh: pytest: command not found',
    }],
  },
});

function render(loop: LoopRecord, t = tKo): string {
  const services: AppServices = { t, bridge: new Bridge(devHost()), store: new Store() };
  return renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopWhyStopped, { loop })));
}

describe('MC-274: why a loop stopped', () => {
  it('names the criterion, its command and folder, and what the shell said', () => {
    const why = whyStopped(unrunnable, tKo);
    expect(why?.sentences).toEqual(['Python 테스트 기준(pytest, server 폴더)을 실행할 수 없어 시작 전에 멈췄습니다: 명령을 찾지 못했습니다.']);
    expect(why?.fixes[1]).toContain('.venv/bin/python -m pytest');
    expect(whyStopped(unrunnable, tEn)?.sentences[0]).toBe(
      'Stopped before the start: the criterion Python 테스트 (pytest, server folder) could not run: the command was not found.',
    );
  });

  it('shows the details, the output in a collapsible block, the fixes and a restart, in a card without an edge stripe', () => {
    const html = render(unrunnable);
    expect(html).toContain('왜 멈췄나');
    expect(html).toContain('기준을 실행할 수 없음');
    expect(html).toContain('<dd class="mono">pytest</dd>');
    expect(html).toContain('<dd>server 폴더</dd>');
    expect(html).toContain('<dd class="mono">127</dd>');
    expect(html).toContain('<details class="loop-why-output"><summary>출력 끝부분</summary><pre class="mono">collecting\nsh: pytest: command not found</pre></details>');
    expect(html).toContain('어떻게 하면 되나');
    expect(html).toContain('data-testid="loop-why-restart"');
    expect(html).toContain('class="loop-dot tone-err"');
    expect(html).not.toMatch(/border-left|borderLeft/);
  });

  it('a limit names what still fails, a repeated failure what failed twice', () => {
    const limit = loopOf({
      stopReason: 'maxIterations',
      iterations: [],
      limits: { maxIterations: 3, maxMinutes: 360, maxCostUsd: 5 },
      stopDetail: {
        reason: 'maxIterations',
        phase: 'iteration',
        iteration: 3,
        criteria: [{ id: 'c2', title: 'Python 테스트', command: 'pytest', cwd: 'server', exitCode: 1, cause: 'failed', output: '1 failed' }],
      },
    });
    expect(whyStopped(limit, tKo)?.sentences[0]).toBe('반복 3번을 다 썼지만 Python 테스트 기준(pytest, server 폴더)이 아직 통과하지 않아 멈췄습니다.');
    const same = loopOf({ stopReason: 'sameFailure', stopDetail: { ...limit.stopDetail!, reason: 'sameFailure' } });
    expect(whyStopped(same, tKo)?.sentences[0]).toBe('Python 테스트 기준(pytest, server 폴더)이 고친 뒤에도 같은 방식으로 다시 실패해 멈췄습니다.');
    // MC-527: one that came back after others in between names the turn it was seen in.
    const back = loopOf({ stopReason: 'sameFailure', stopDetail: { ...limit.stopDetail!, reason: 'sameFailure', returnedRound: 1 } });
    expect(whyStopped(back, tKo)?.sentences).toEqual([
      'Python 테스트 기준(pytest, server 폴더)에서 1번째 반복의 실패가 다시 나타났습니다. 고칠 때마다 같은 실패들이 번갈아 되풀이돼 멈췄습니다.',
    ]);
    const unnamed = loopOf({ stopReason: 'sameFailure', stopDetail: { reason: 'sameFailure', phase: 'iteration', returnedRound: 2 } });
    expect(whyStopped(unnamed, tEn)?.sentences).toEqual(['Stopped: the failure of turn 2 came back. The fixes were going round in circles.']);
  });

  it('a failed setup names its command and keeps its output', () => {
    const prepare = loopOf({
      stopReason: 'prepareFailed',
      stopDetail: { reason: 'prepareFailed', phase: 'prepare', command: 'npm ci', message: 'setup failed', output: 'npm ERR! 404' },
    });
    const why = whyStopped(prepare, tKo);
    expect(why?.sentences).toEqual(['워크트리 준비 명령(npm ci)이 실패해 시작 전에 멈췄습니다.']);
    expect(render(prepare)).toContain('npm ERR! 404');
  });

  it('a record from before the detail still says why, from its stop reason and failed criteria', () => {
    const old = loopOf({ stopReason: 'sameFailure', stopDetail: undefined });
    expect(whyStopped(old, tKo)?.sentences[0]).toBe('Python 테스트 기준(pytest, server 폴더)이 고친 뒤에도 같은 방식으로 다시 실패해 멈췄습니다.');
    const oldUnrunnable = loopOf({ stopReason: 'criterionUnrunnable', stopDetail: null, criteria: [] });
    expect(whyStopped(oldUnrunnable, tKo)?.sentences).toEqual(['기준 명령을 이 폴더에서 실행할 수 없어 시작 전에 멈췄습니다.']);
  });

  it('the person’s stop says where, without fixes; a loop that passed or runs has no card', () => {
    const person = loopOf({ state: 'stopped', stopReason: 'person', stopDetail: { reason: 'person', phase: 'iteration', iteration: 2 } });
    const why = whyStopped(person, tKo);
    expect(why?.sentences).toEqual(['2번째 턴 중에 직접 멈췄습니다.']);
    expect(why?.fixes).toEqual([]);
    expect(why?.offersRestart).toBe(false);
    expect(whyStopped(loopOf({ state: 'passed', stopReason: 'passed' }), tKo)).toBeNull();
    expect(render(loopOf({ state: 'running', stopReason: null }))).toBe('');
  });
});

it('keeps a newer host stop reason visible without offering restart', () => {
  const why = whyStopped(loopOf({ state: 'failed', stopReason: 'futureReason', stopDetail: null }), tKo);
  expect(why?.sentences).toEqual(['futureReason']);
  expect(why?.offersRestart).toBe(false);
});
