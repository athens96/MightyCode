import { describe, expect, it } from 'vitest';
import { loopContinues, mergeStepLine } from './model';
import type { LoopRecord } from './types';

const t = (key: string, vars?: Record<string, unknown>) => (vars ? `${key}${JSON.stringify(vars)}` : key);

const criteria = [
  { id: 'c1', text: '타입 검사', check: { kind: 'verifyConfig', name: 'typecheck', command: 'tsc' }, level: 'L1', status: 'passed', evidence: null },
  { id: 'c2', text: '단위 테스트', check: { kind: 'command', name: 'test', command: 'npm test' }, level: 'L2', status: 'failed', evidence: null },
] as unknown as LoopRecord['criteria'];

describe('0.7.1 review: the loop finish flow', () => {
  it('a completed loop (루프 완료) is never offered 계속', () => {
    const ended = { state: 'stopped', stopReason: 'person' } as const;
    expect(loopContinues({ ...ended, completedAt: null }, true)).toBe(true);
    expect(loopContinues({ ...ended, completedAt: '2026-12-06T00:00:00Z' }, true)).toBe(false);
  });

  it('a merge step that gave up names the criteria that still failed', () => {
    const line = mergeStepLine(
      { criteria, mergeStep: { stage: 'stuck', attempt: 3, startedAt: 'x', note: 'gave up', failed: ['c2'] } },
      'main',
      t,
    );
    expect(line).toContain('loop.ui.merge.stuck');
    expect(line).toContain('단위 테스트');
  });
});
