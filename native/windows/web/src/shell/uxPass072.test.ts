import { describe, expect, it } from 'vitest';
import { conditionsProblem, hostRule, ruleOf } from './botWizardRules';

describe('ux pass 0.7.2 bot wizard condition fixes', () => {
  it('rejects bare @ handles and empty comma-separated lists at the condition validation step', () => {
    expect(conditionsProblem([{ field: 'data.bot', op: 'eq', value: '@', ifPresent: false }])).toBe('bot.wizard.rule.incomplete');
    expect(conditionsProblem([{ field: 'data.bot', op: 'eq', value: ' @@ ', ifPresent: false }])).toBe('bot.wizard.rule.incomplete');
    expect(conditionsProblem([{ field: 'data.bot', op: 'in', value: '@, @@', ifPresent: false }])).toBe('bot.wizard.rule.incomplete');
    expect(conditionsProblem([{ field: 'author', op: 'in', value: ', ,', ifPresent: false }])).toBe('bot.wizard.rule.incomplete');
    expect(conditionsProblem([{ field: 'data.bot', op: 'eq', value: '@@release', ifPresent: false }])).toBeNull();
  });

  it('normalizes repeated @ prefixes on data.bot handles in hostRule', () => {
    const rule = {
      ...ruleOf({ do: 'ask' }),
      conditions: [
        { field: 'data.bot', op: 'eq' as const, value: ' @@release ', ifPresent: false },
        { field: 'data.bot', op: 'in' as const, value: '@ci, @@ops', ifPresent: false },
      ],
    };
    expect(hostRule(rule).where).toEqual([
      { field: 'data.bot', op: 'eq', value: 'release' },
      { field: 'data.bot', op: 'in', value: ['ci', 'ops'] },
    ]);
  });
});
