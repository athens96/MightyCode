import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotMemoryView, type BotMemoryActions, type BotMemoryViewProps } from './BotMemory';
import botMemoryCss from './botMemory.css?raw';
import {
  diffCounts, draftApplicable, hitKindKey, snippetParts, userTooLong, utf8Bytes, type BotMemoryState, type TidyDraft,
} from './botMemoryRules';

const t = translator([en]);
const none = () => {};
const actions: BotMemoryActions = {
  onTab: none, onMakeDraft: none, onApplyDraft: none, onDiscardDraft: none, onUserText: none, onSaveUser: none, onFlush: none, onSummaries: none,
  onQuery: none, onThisBot: none, onSearch: none, onClose: none,
};
const state = (over: Partial<BotMemoryState> = {}): BotMemoryState => ({
  handle: 'reviewer', notes: ['CI runs on main', 'PRs need a label'], maxNotes: 100, tidyAt: 80, tidyOffered: false,
  user: '# Me', userMax: 4096, flush: true, ...over,
});
const draft = (over: Partial<TidyDraft> = {}): TidyDraft => ({
  draft: '- ci runs on main.\n',
  diff: [{ kind: 'removed', text: 'CI runs on main' }, { kind: 'same', text: 'ci runs on main.' }],
  before: 2, after: 1, secrets: 0, ...over,
});
const draw = (over: Partial<BotMemoryViewProps> = {}) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices },
  createElement(BotMemoryView, {
    state: state(), tab: 'notes', draft: null, userText: '# Me', query: '', thisBot: false, hits: null, note: null, busy: false, actions, ...over,
  })));

describe('the bot memory panel (MC-184)', () => {
  it('lists the notes with their count and offers a tidy past the line count with a dot', () => {
    const html = draw();
    expect(html).toContain('@reviewer');
    expect(html).toContain('2/100 notes');
    expect(html).toContain('CI runs on main');
    expect(html).toContain('data-testid="bot-memory-make-draft"');
    expect(html).not.toContain('tone-dot');
    const offered = draw({ state: state({ tidyOffered: true }) });
    expect(offered).toContain('class="tone-dot dot-wait"');
    expect(offered).toContain(t('bot.memory.tidy.offered', { count: 80 }));
  });

  it('shows reference names and orders pinned notes first', () => {
    const html = draw({ state: state({ pinned: ['PRs need a label'], references: ['guide.md'] }) });
    expect(html.indexOf('PRs need a label')).toBeLessThan(html.indexOf('CI runs on main'));
    expect(html).toContain('guide.md');
    expect(html).toContain(t('bot.memory.unpin'));
  });

  it('shows a tidy draft as a diff, applied only by the button and never with a secret in it', () => {
    const html = draw({ draft: draft() });
    expect(html).toContain('data-kind="removed"');
    expect(html).toContain('data-kind="same"');
    expect(html).toContain('2 → 1 notes');
    expect(html).not.toMatch(/data-testid="bot-memory-apply"[^>]*disabled/);
    const secret = draw({ draft: draft({ secrets: 1 }) });
    expect(secret).toContain(t('bot.memory.tidy.secret'));
    expect(secret).toMatch(/disabled=""[^>]*data-testid="bot-memory-apply"/);
    const nothing = draw({ draft: draft({ diff: [{ kind: 'same', text: 'a' }], before: 1, after: 1 }) });
    expect(nothing).toContain(t('bot.memory.tidy.nothing'));
  });

  it('edits USER.md within its byte limit with the save switch', () => {
    const html = draw({ tab: 'user', userText: '# Me\nI review in Korean' });
    expect(html).toContain('data-testid="bot-memory-user"');
    expect(html).toContain(t('bot.memory.flush'));
    expect(html).toContain('checked=""');
    expect(html).not.toMatch(/disabled=""[^>]*data-testid="bot-memory-save-user"/);
    const over = draw({ tab: 'user', userText: 'x'.repeat(4097) });
    expect(over).toContain('bot-memory-count over');
    expect(over).toMatch(/disabled=""[^>]*data-testid="bot-memory-save-user"/);
    expect(draw({ tab: 'user' })).toMatch(/disabled=""[^>]*data-testid="bot-memory-save-user"/);
  });

  it('marks the words a search found', () => {
    const html = draw({ tab: 'search', query: 'main', hits: [{ kind: 'report', bot: '@reviewer', at: '', snippet: 'Reviewed PR 12 on «main»' }] });
    expect(html).toContain('<mark>main</mark>');
    expect(html).toContain('>Report<');
    expect(draw({ tab: 'search', hits: [] })).toContain(t('bot.memory.search.empty'));
  });

  it('keeps its cards uniformly bordered: no coloured edge stripe', () => {
    const cardRules = [...botMemoryCss.matchAll(/\.bot-memory-(?:card|switch|diff-line|warn|note)\b[^{]*\{[^}]*\}/g)].map((m) => m[0]).join('\n');
    expect(cardRules).not.toMatch(/\bborder-left\b|\bborder-inline-start\b/);
    expect(cardRules).not.toMatch(/box-shadow\s*:[^;]*\binset\s+[1-9]/);
  });
});

describe('the bot memory rules (MC-184)', () => {
  it('measures USER.md in UTF-8 bytes, trimmed as it is saved', () => {
    expect(utf8Bytes('  ab  ')).toBe(2);
    expect(utf8Bytes('가')).toBe(3);
    expect(userTooLong('가'.repeat(1366), 4096)).toBe(true);
    expect(userTooLong('가'.repeat(1365), 4096)).toBe(false);
  });

  it('applies a draft only when it changes something and holds no secret', () => {
    expect(diffCounts(draft().diff)).toEqual({ removed: 1, added: 0 });
    expect(draftApplicable(draft())).toBe(true);
    expect(draftApplicable(draft({ secrets: 2 }))).toBe(false);
    expect(draftApplicable(draft({ diff: [{ kind: 'same', text: 'a' }] }))).toBe(false);
    expect(draftApplicable(null)).toBe(false);
  });

  it('splits a snippet at the found words', () => {
    expect(snippetParts('a «b» c «d»')).toEqual([
      { text: 'a ', found: false }, { text: 'b', found: true }, { text: ' c ', found: false }, { text: 'd', found: true },
    ]);
    expect(snippetParts('plain')).toEqual([{ text: 'plain', found: false }]);
    expect(hitKindKey('report')).toBe('bot.memory.kind.report');
    expect(hitKindKey('note')).toBe('bot.memory.kind.note');
  });
});
