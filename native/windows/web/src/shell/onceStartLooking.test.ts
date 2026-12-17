// MC-446: 이대로 시작 stays off while the address is still being looked at (the host refuses it too), and comes on once the look
// came back with posts to tell apart.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { OnceDraftView } from './OnceRequests';
import type { OnceDraftCard } from './onceRequestRules';

const t = translator([ko]);
const none = () => {};
const card = (over: Partial<OnceDraftCard>): OnceDraftCard => ({
  id: 'd1', handle: 'kong', summary: '수영장 공지에서 새 신청 글을 확인해 이 대화에 한 번 알려드릴게요.', facts: [], gaps: [], warnings: [],
  blocked: false, looking: false, url: 'https://swim.example.com/notice', keywords: ['신청'], ...over,
});
const startButton = (c: OnceDraftCard) => {
  const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices },
    createElement(OnceDraftView, { card: c, busy: false, onStart: none, onFix: none, onCancel: none })));
  const button = html.match(/<button[^>]*data-testid="once-start"[^>]*>/)?.[0] ?? '';
  return { html, disabled: /\sdisabled=""/.test(button) };
};

describe('one-time request start (MC-446)', () => {
  it('cannot start while the address is still being looked at', () => {
    const looking = startButton(card({ looking: true }));
    expect(looking.disabled).toBe(true);
    expect(looking.html).toContain(ko['botOnce.checking']);
  });

  it('cannot start on a sign-in or a page with no posts to tell apart', () => {
    expect(startButton(card({ blocked: true })).disabled).toBe(true);
  });

  it('starts once the look came back and nothing is open', () => {
    expect(startButton(card({})).disabled).toBe(false);
  });

  it('has the words the host refuses an early start with', () => {
    expect(ko['botOnce.error.looking']).toBeTruthy();
  });
});
