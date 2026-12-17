// MC-446: ticking 새 글이면 모두 after typing words sends that choice, not the words the box greys out, so what is registered is what
// the person chose.
import { describe, expect, it } from 'vitest';
import { onceAnswered, onceAnswers, type OnceDraftCard } from './onceRequestRules';

const card: OnceDraftCard = {
  id: 'd1', handle: 'kong', summary: 's', facts: [], warnings: [], blocked: false, looking: false,
  gaps: [{ kind: 'condition', ask: '무엇이 올라오면 알려 드릴까요?' }], url: 'https://swim.example.com/notice', keywords: [],
};
const form = (over: Partial<{ url: string; until: string; words: string; anyNew: boolean; confirm: boolean }> = {}) =>
  ({ url: '', until: '', words: '', anyNew: false, confirm: false, ...over });

describe('새 글이면 모두 (MC-446)', () => {
  it('wins over words typed before it was ticked', () => {
    expect(onceAnswers(card, form({ words: '신청, 접수', anyNew: true }))).toEqual({ anyNew: true });
    expect(onceAnswered(card, form({ words: '신청', anyNew: true }))).toBe(true);
  });

  it('leaves the words when it is not ticked', () => {
    expect(onceAnswers(card, form({ words: '신청, 접수' }))).toEqual({ keywords: ['신청', '접수'] });
  });
});
