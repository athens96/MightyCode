// MC-439: two jobs of one bot that say the same stay two cards; the same job's same words fold under one line, each run still its own.
import { describe, expect, it } from 'vitest';
import { foldSameResults, isSameResults, type BotReport } from './reportRules';

const report = (id: string, job: string, status: BotReport['status'] = 'report', summary = '새 소식이 없었어요.'): BotReport => ({
  id, handle: '콩이', status, summary, items: [], at: `2026-12-16T0${id.length}:10:00Z`, record: 'r-' + id, job, read: false, repeat: 1,
});

describe('foldSameResults', () => {
  it('keeps two jobs saying the same apart, each with its own record', () => {
    const shown = foldSameResults([report('a', '도서관 공지 확인'), report('b', '수영장 공지 확인')]);
    expect(shown.map((e) => (isSameResults(e) ? e.key : e.id))).toEqual(['a', 'b']);
    const pool = shown.find((e) => !isSameResults(e) && e.job === '수영장 공지 확인') as BotReport;
    expect(pool.record).toBe('r-b');
  });

  it("folds one job's same words under one line, where the first stands, every run kept", () => {
    const shown = foldSameResults([report('a', '수영장'), report('x', '도서관', 'report', '새 공지 1건'), report('b', '수영장')]);
    expect(shown).toHaveLength(2);
    const group = shown[0];
    if (!group || !isSameResults(group)) throw new Error('expected the two runs folded first');
    expect(group.first.id).toBe('a');
    expect(group.job).toBe('수영장');
    expect(group.reports.map((r) => [r.id, r.record])).toEqual([['a', 'r-a'], ['b', 'r-b']]);
  });

  it('never folds what needs the person or what failed', () => {
    const shown = foldSameResults([report('a', '수영장', 'needs'), report('b', '수영장', 'needs'), report('c', '수영장', 'failed'), report('d', '수영장', 'failed')]);
    expect(shown.every((e) => !isSameResults(e))).toBe(true);
    expect(shown).toHaveLength(4);
  });

  it('keeps reports apart when their links differ', () => {
    const one = { ...report('a', '수영장'), items: [{ text: '공지', url: 'https://example.com/1' }] };
    const two = { ...report('b', '수영장'), items: [{ text: '공지', url: 'https://example.com/2' }] };
    expect(foldSameResults([one, two]).every((e) => !isSameResults(e))).toBe(true);
  });
});
