import { describe, expect, it } from 'vitest';
import { actionProblem, hostRule, ruleOf, validUntil } from './botWizardRules';

describe('a trigger that waits (MC-140)', () => {
  it('reads and writes how many times it starts in all and its deadline', () => {
    const rule = ruleOf({ do: 'ask', policy: { maxRuns: 1, until: '2026-12-05 18:00' } });
    expect([rule.maxRuns, rule.until]).toEqual(['1', '2026-12-05 18:00']);
    expect(hostRule(rule).policy).toEqual({ maxRuns: 1, until: '2026-12-05 18:00' });
    expect(hostRule(ruleOf({ do: 'ask' })).policy).toEqual({});
  });

  it('refuses a number out of range and a deadline that is no time', () => {
    const rule = ruleOf({ do: 'ask' });
    expect(actionProblem({ ...rule, maxRuns: '1', until: ' 2026-12-05 ' })).toBeNull();
    expect(actionProblem({ ...rule, maxRuns: '0' })).toBe('bot.wizard.rule.badNumber');
    expect(actionProblem({ ...rule, maxRuns: '1001' })).toBe('bot.wizard.rule.badNumber');
    expect(actionProblem({ ...rule, until: 'tomorrow' })).toBe('bot.wizard.rule.badUntil');
  });

  it('takes a day, a minute and an RFC 3339 time', () => {
    for (const good of ['2026-12-05', '2026-12-05 18:00', '2026-12-05T18:00', '2026-12-05T18:00:00Z', '2026-12-05T18:00:00+09:00']) expect(validUntil(good), good).toBe(true);
    for (const bad of ['', '2026-02-30', '2026-13-01', '2026-12-05 24:00', '18:00']) expect(validUntil(bad), bad).toBe(false);
  });
});
