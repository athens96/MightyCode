import { describe, expect, it } from 'vitest';
import type { LoopRecord } from '../loops/types';
import { crossedLoopGap, emptyState, reduce } from '../store/store';
import { hostRule, ruleOf } from './botWizardRules';

const loop = (id: string, title: string): LoopRecord => ({ id, title } as unknown as LoopRecord);

describe('release review 0.7.2 fixes', () => {
  it('detects when a delta arrived before initial loopList settled so Shell re-fetches instead of losing the delta', () => {
    const afterDelta = reduce(emptyState, {
      kind: 'loops',
      enabled: true,
      delta: true,
      rev: 7,
      order: ['l1'],
      loops: [loop('l1', 'new')],
    });
    expect(crossedLoopGap(afterDelta.loops)).toBe(true);

    const afterCrossedList = reduce(afterDelta, {
      kind: 'loops',
      enabled: true,
      rev: 6,
      loops: [loop('l1', 'stale')],
    });
    expect(afterCrossedList.loops.rev).toBe(6);
    // Older than the dropped delta: the list is read again.
    expect(crossedLoopGap(afterCrossedList.loops)).toBe(true);
  });

  it('strips leading @ from data.bot conditions in hostRule so loopBotPreset matches loop events', () => {
    const rule = {
      ...ruleOf({ do: 'ask' }),
      conditions: [
        { field: 'data.bot', op: 'eq' as const, value: ' @release ', ifPresent: false },
        { field: 'data.bot', op: 'in' as const, value: '@ci, release', ifPresent: false },
        { field: 'author', op: 'eq' as const, value: '@octocat', ifPresent: false },
      ],
    };
    const host = hostRule(rule);
    expect(host.where).toEqual([
      { field: 'data.bot', op: 'eq', value: 'release' },
      { field: 'data.bot', op: 'in', value: ['ci', 'release'] },
      { field: 'author', op: 'eq', value: '@octocat' },
    ]);
  });
});
