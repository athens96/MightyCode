// MC-526: 다음 루프 개선: the card asks before anything is kept, and says what a loop was given.
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import { createElement, type ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Bridge } from '../bridge/bridge';
import { devHost } from '../bridge/devHost';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { LoopPointsCard, pointFactWords, SavedLoopPoints } from './LoopPoints';
import { buildWorkspaceLoopStartArgs } from './model';
import type { LoopPointsAnswer, LoopRecord, NextLoopPoint } from './types';

const t = translator([ko]);

const point: NextLoopPoint = {
  at: '2026-12-24T00:00:00Z',
  state: 'proposed',
  situation: '문구를 더할 때',
  action: '모바일 사본도 함께 바꾼다',
  evidence: [{ kind: 'criterion', n: 2, criterion: 'c1', text: '문구 검사', times: 3 }],
  agent: 'codex',
};
const loopOf = (over: Partial<LoopRecord>): LoopRecord => ({
  id: 'l', paneId: 'p', workspaceId: 'w', title: 't', goal: 'g', state: 'passed', phase: 'done', criteria: [],
  limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 }, iterations: [],
  guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
  costUsd: 0, startedAt: '2026-12-24T00:00:00Z', ...over,
});
function render(node: ReactElement, words = t): string {
  const services: AppServices = { t: words, bridge: new Bridge(devHost()), store: new Store() };
  return renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, node));
}
const card = (over: Partial<LoopRecord>, words = t) => render(createElement(LoopPointsCard, { loop: loopOf(over) }), words);

describe('MC-526: 다음 루프 개선', () => {
  it('shows a found point with its evidence and the three choices', () => {
    const html = card({ nextLoopPoint: point });
    expect(html).toContain('확인 필요');
    expect(html).toContain('문구를 더할 때');
    expect(html).toContain('2번째 턴 · 문구 검사 실패 (모두 3번)');
    for (const id of ['save', 'edit', 'drop']) expect(html).toContain(`data-testid="loop-point-${id}"`);
    expect(card({ nextLoopPoint: point }, translator([en]))).toContain('Turn 2 · 문구 검사 failed (3 times in all)');
  });

  it('a saved point has nothing left to decide', () => {
    const html = card({ nextLoopPoint: { ...point, state: 'saved' } });
    expect(html).toContain('저장함');
    // Said of a point that may be switched off or deleted since.
    expect(html).toContain('켜 둔 동안');
    expect(html).not.toContain('loop-point-save"');
  });

  it('draws nothing when there was nothing to keep, unless the loop was given points', () => {
    expect(card({})).toBe('');
    for (const state of ['nothing', 'dropped'] as const) expect(card({ nextLoopPoint: { at: '', state } })).toBe('');
    const html = card({ usedPoints: [{ id: 'e', text: 'when x\n→ do y' }] });
    expect(html).toContain('이 루프가 받은 개선점 1개');
    expect(html).toContain('→ do y');
    expect(html).not.toContain('확인 필요');
  });

  it('names a taken-back improvement by its point of view, and strips control characters', () => {
    expect(pointFactWords({ kind: 'improvement', n: 1, text: 'security', times: 1 }, t)).toBe('통과 후 개선 1 · 보안 되돌림');
    expect(pointFactWords({ kind: 'judge', n: 2, text: 'no\u202etest', times: 1 }, t)).not.toContain('\u202e');
  });

  it('says which saved points go along, and compares only when there are loops on both sides', () => {
    const answer: LoopPointsAnswer = {
      points: [
        { id: 'a', text: 'A', on: true, given: true },
        { id: 'b', text: 'B', on: true, given: false },
        { id: 'c', text: 'C', on: false, given: false },
      ],
      most: 3,
      comparison: { with: { loops: 2, repairs: 3, rejections: 0 }, without: { loops: 3, repairs: 10, rejections: 1 } },
    };
    const saved = (value: LoopPointsAnswer | null, error: string | null = null) =>
      render(createElement(SavedLoopPoints, { points: { answer: value, busy: false, error, change: () => {} } }));
    const html = saved(answer);
    expect(html).toContain('다음 루프에 전달</span>');
    expect(html).toContain('고정한 것 먼저, 그다음 최신순으로 3개만');
    expect(html).toContain('꺼짐');
    expect(html).toContain('받은 루프 2개 · 루프마다 수리 1.5회, 판정 반대 0회');
    expect(html).toContain('받지 않은 루프 3개 · 루프마다 수리 3.3회, 판정 반대 0.3회');
    const one = { ...answer, comparison: { ...answer.comparison, with: { loops: 0, repairs: 0, rejections: 0 } } };
    expect(saved(one)).not.toContain('loop-points-compare');
    expect(saved({ ...answer, points: [] })).toBe('');
    // A failed switch or delete says so and keeps the list.
    const failed = saved(answer, 'already deleted');
    expect(failed).toContain('role="alert">already deleted');
    expect(failed.match(/data-testid="loop-point-saved"/g)).toHaveLength(3);
    expect(saved(null, 'no host')).toContain('no host');
  });

  it('a loop says so only when it takes none of the saved points', () => {
    const form = {
      goal: 'g', maxIterations: '5', maxMinutes: '60', maxCostUsd: '5',
      criteria: [{ id: 'c1', text: 'x', enabled: true, check: { kind: 'command' as const, command: 'true' }, level: 'L2' }],
    };
    const args = (use?: boolean) => {
      const built = buildWorkspaceLoopStartArgs({ workspaceId: 'w', agent: 'claude', model: '' }, form, undefined, null, false, use);
      if (!built.ok) throw new Error(built.errorKey);
      return built.args;
    };
    expect(args()).not.toHaveProperty('usePoints');
    expect(args(false).usePoints).toBe(false);
  });
});
