// MC-218: the phone reads a judgement the work kept from the judge ('withheld') as no judgement, and says why the loop paused.
import { parseLoop, pauseReasonWords, verdictChip } from '@/lib/loops';

const t = ((key: string) => key) as never;

describe('MC-218: a withheld judgement on the phone', () => {
  it('is said as no judgement, never as a pass', () => {
    const loop = parseLoop({
      id: 'l',
      paneId: 'p',
      workspaceId: 'w',
      goal: 'goal',
      state: 'paused',
      pauseReason: 'judgeWithheld',
      criteria: [],
      judgements: [{ at: '2026-12-03T00:00:00Z', verdict: 'withheld', reason: 'too large', costUsd: 0 }],
    });
    expect(loop).toBeDefined();
    const judgement = loop!.judgements?.[0];
    expect(judgement?.verdict).toBe('unavailable');
    expect(verdictChip(judgement!, t)).toEqual({ label: 'loop.ui.judge.unavailable', tone: 'wait' });
    expect(pauseReasonWords(loop!, t)).toBe('loop.ui.pause.judgeWithheld');
  });
});
