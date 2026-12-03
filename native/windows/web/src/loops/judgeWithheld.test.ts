// MC-218: a judgement the work kept from the judge ('withheld': an SSH folder too large to hand over) is shown as no judgement,
// never as a pass, and the loop that paused for it says why.
import { describe, expect, it } from 'vitest';
import { noJudgement, pauseReasonWords, verdictChip } from './model';

const t = ((key: string) => key) as never;

describe('MC-218: a withheld judgement', () => {
  it('is no judgement, shown as one that is missing', () => {
    expect(noJudgement('withheld')).toBe(true);
    expect(noJudgement('unavailable')).toBe(true);
    expect(noJudgement('met')).toBe(false);
    expect(noJudgement('notMet')).toBe(false);
    expect(noJudgement(undefined)).toBe(false);
    expect(verdictChip({ verdict: 'withheld' }, t)).toEqual({ label: 'loop.ui.judge.unavailable', tone: 'wait' });
  });

  it('pauses the loop with its own words', () => {
    expect(pauseReasonWords({ state: 'paused', pauseReason: 'judgeWithheld' }, t)).toBe('loop.ui.pause.judgeWithheld');
    expect(pauseReasonWords({ state: 'passed', pauseReason: 'judgeWithheld' }, t)).toBe('');
  });
});
