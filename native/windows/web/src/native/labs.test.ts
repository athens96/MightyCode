import { describe, expect, it } from 'vitest';
import { groupCategories } from './Surfaces';

describe('MC-228: Settings Labs category grouping', () => {
  it('places labs at the end of the final settings card after about', () => {
    const ids = ['general', 'models', 'styles', 'remote', 'companion', 'tools', 'about', 'labs'].map((id) => ({ id }));
    expect(groupCategories(ids).map((g) => g.map((item) => item.id))).toEqual([
      ['general', 'models', 'styles'],
      ['remote', 'companion'],
      ['tools', 'about', 'labs'],
    ]);
  });
});
