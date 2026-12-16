// MC-448: 상단 고정 (display only) apart from 새 대화에도 적용: the preview of what the next new conversation is told, the question
// before a note is chosen, and the room the chosen notes take.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import ja from '@locales/ja.json';
import zh from '@locales/zh.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { ApplyConfirm, BotMemoryView, SentPreview, type BotMemoryActions } from './BotMemory';
import botMemoryCss from './botMemory.css?raw';
import { applyCheck, bytesOf, notSent, toldBytes, type BotMemoryState } from './botMemoryRules';

const t = translator([en]);
const none = () => {};
const actions: BotMemoryActions = {
  onTab: none, onMakeDraft: none, onApplyDraft: none, onDiscardDraft: none, onUserText: none, onSaveUser: none, onFlush: none, onSummaries: none,
  onQuery: none, onThisBot: none, onSearch: none, onClose: none,
};
const state = (over: Partial<BotMemoryState> = {}): BotMemoryState => ({
  handle: 'reviewer', notes: ['결과는 세 줄로 요약하기', 'CI runs on main', 'PRs need a label'], maxNotes: 100, tidyAt: 80, tidyOffered: false,
  user: '', userMax: 4096, flush: true, applied: [], sent: ['결과는 세 줄로 요약하기', 'CI runs on main', 'PRs need a label'], appliedMax: 3072, promptMax: 6144,
  ...over,
});
const wrap = (el: ReturnType<typeof createElement>, tr = t) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t: tr } as unknown as AppServices }, el));

describe('choosing notes for new conversations (MC-448)', () => {
  it('a pinned note is not applied: the pin only orders the list', () => {
    const html = wrap(createElement(BotMemoryView, {
      state: state({ pinned: ['PRs need a label'] }), tab: 'notes', draft: null, userText: '', query: '', thisBot: false, hits: null, note: null, busy: false, actions,
    }));
    expect(html).toContain('data-testid="bot-memory-sent"');
    expect(html).not.toContain('data-applied="true"');
    expect(html).toContain(t('bot.memory.applied.hint'));
    expect(html).toContain(t('bot.memory.applied.effects'));
    expect(html.match(/data-testid="bot-memory-choose"/g)?.length).toBe(3);
    expect(html).not.toContain('data-testid="bot-memory-clear-applied"');
  });

  it('marks the applied notes, offers 적용 해제 on each and clears them all at once', () => {
    const html = wrap(createElement(BotMemoryView, {
      state: state({ applied: ['결과는 세 줄로 요약하기'] }), tab: 'notes', draft: null, userText: '', query: '', thisBot: false, hits: null, note: null, busy: false, actions,
    }));
    expect(html).toContain('data-testid="bot-memory-unapply"');
    expect(html).toContain('data-testid="bot-memory-clear-applied"');
    expect(html).toContain('class="tone-dot dot-done"');
    expect(html).toContain(t('bot.memory.applied.badge'));
  });

  it('previews exactly the host list of what is sent, and says how many are left out', () => {
    const s = state({ notes: ['a', 'b', 'c', 'd'], applied: ['a'], sent: ['a', 'c', 'd'] });
    const html = wrap(createElement(SentPreview, { state: s, busy: false }));
    const lines = [...html.matchAll(/<li data-applied="(true|false)">.*?<span>([^<]*)<\/span><\/li>/g)].map((m) => [m[1], m[2]]);
    expect(lines).toEqual([['true', 'a'], ['false', 'c'], ['false', 'd']]);
    expect(notSent(s)).toBe(1);
    expect(html).toContain(t('bot.memory.sent.left', { count: 1 }));
    expect(wrap(createElement(SentPreview, { state: state({ notes: [], sent: [] }), busy: false }))).toContain(t('bot.memory.sent.empty'));
  });

  it('asks before choosing, with the words of the story, for this bot only', () => {
    const ko_ = translator([ko]);
    const html = wrap(createElement(ApplyConfirm, { state: state(), note: '결과는 세 줄로 요약하기', busy: false, onCancel: none }), ko_);
    expect(html).toContain('‘결과는 세 줄로 요약하기’를 이 봇의 새 대화에 포함합니다. 다른 봇에는 적용하지 않아요.');
    expect(html).toContain('>새 대화에도 적용</button>');
    expect(html).not.toMatch(/disabled=""[^>]*data-testid="bot-memory-apply-note"/);
  });

  it('says before saving when the chosen notes would not fit, names what to shorten, and unchooses nothing', () => {
    const long = (n: number) => `${n} ${'가'.repeat(290)}`;
    const applied = [long(1), long(2), long(3)];
    const s = state({ notes: [...applied, long(4), '🙂 short'], applied });
    const check = applyCheck(s, long(4));
    expect(check.fits).toBe(false);
    expect(check.over).toBe(bytesOf(applied) + toldBytes(long(4)) - 3072);
    expect(check.trim.length).toBeGreaterThan(0);
    expect(s.applied).toEqual(applied);
    const html = wrap(createElement(ApplyConfirm, { state: s, note: long(4), busy: false, onCancel: none }));
    expect(html).toContain('role="alert"');
    expect(html).toContain('data-testid="bot-memory-apply-trim"');
    expect(html).toMatch(/disabled=""[^>]*data-testid="bot-memory-apply-note"/);
    expect(applyCheck(s, '🙂 short').fits).toBe(true);
    expect(applyCheck(s, long(1)).fits).toBe(true);
  });

  it('counts bytes as the host does: whole characters, Korean and emoji included', () => {
    expect(toldBytes('가')).toBe(6);
    expect(toldBytes('🙂')).toBe(7);
    expect(toldBytes('a')).toBe(4);
    expect(applyCheck({ applied: [], appliedMax: 7 }, '🙂').fits).toBe(true);
    expect(applyCheck({ applied: [], appliedMax: 6 }, '🙂').fits).toBe(false);
  });

  it('has every new key in every language, and keeps the cards uniformly bordered', () => {
    const keys = Object.keys(en).filter((k) => /^bot\.memory\.(apply|unapply|applied|sent)\b/.test(k));
    expect(keys.length).toBe(14);
    for (const table of [ko, ja, zh] as Record<string, string>[]) for (const k of keys) expect(table[k], k).toBeTruthy();
    const rules = [...botMemoryCss.matchAll(/\.bot-memory-(?:sent|kind)\b[^{]*\{[^}]*\}/g)].map((m) => m[0]).join('\n');
    expect(rules).not.toMatch(/\bborder-left\b|\bborder-inline-start\b/);
  });
});
