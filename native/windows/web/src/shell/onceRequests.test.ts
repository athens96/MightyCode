// MC-446 / MC-447: a one-time request's draft card (only what is open is asked; 이대로 시작 / 고치기 / 취소) and its waiting card, the
// same on the bot home and above its chat.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotHomeView, type BotHomeActions } from './BotHome';
import type { BotHomeModel } from './botHomeRules';
import { OnceDraftView, OnceWaitingView } from './OnceRequests';
import onceCss from './onceRequest.css?raw';
import { onceAnswered, onceAnswers, onceLines, onceOpen, type OnceDraftCard, type OnceWaitingCard } from './onceRequestRules';

const tKo = translator([ko]);
const tEn = translator([en]);
const none = () => {};
const wrap = (t: typeof tKo, element: ReturnType<typeof createElement>) =>
  renderToStaticMarkup(createElement(ServicesContext.Provider, { value: { t } as unknown as AppServices }, element));

const draft = (over: Partial<OnceDraftCard> = {}): OnceDraftCard => ({
  id: 'd1', handle: 'kong',
  summary: '12월 18일 금요일 오후 6시까지 swim.example.com/notice에서 ‘신청’ 관련 새 글을 확인해 이 대화에 한 번 알려드릴게요.',
  facts: ['끝나는 때: 12월 18일 금요일 오후 6시', '확인 간격: 1시간마다', '확인하는 컴퓨터: Mac (Mighty Code가 켜져 있을 때)'],
  gaps: [], warnings: ['이 컴퓨터가 꺼져 있거나 잠자기 중이면 확인이 늦어질 수 있어요.'], blocked: false, looking: false,
  url: 'https://swim.example.com/notice', keywords: ['신청'], ...over,
});
const drawDraft = (card: OnceDraftCard, t = tKo) => wrap(t, createElement(OnceDraftView, { card, busy: false, onStart: none, onFix: none, onCancel: none }));
const form = (over: Partial<{ url: string; until: string; words: string; anyNew: boolean; confirm: boolean }> = {}) =>
  ({ url: '', until: '', words: '', anyNew: false, confirm: false, ...over });

const now = new Date(2026, 11, 17, 15, 30);
const waiting = (over: Partial<OnceWaitingCard> = {}): OnceWaitingCard => ({
  id: 'r1', key: 'w:app:t:once-abc', status: 'watching', place: 'swim.example.com/notice', what: '‘신청’ 관련 새 글',
  url: 'https://swim.example.com/notice', until: new Date(2026, 11, 18, 18, 0).toISOString(), untilWords: '12월 18일 금요일 오후 6시',
  lastCheck: new Date(2026, 11, 17, 15, 0).toISOString(), nextCheck: new Date(2026, 11, 17, 16, 0).toISOString(),
  question: '수영장 새 신청 글 올라오면 금요일 저녁까지 알려줘', entry: 'e1', pane: 'p', chatAlive: true, askedAt: '2026-12-17T01:00:00Z', ...over,
});
const drawWaiting = (card: OnceWaitingCard, acts: { cancel?: boolean; question?: boolean } = { cancel: true, question: true }) =>
  wrap(tKo, createElement(OnceWaitingView, {
    card, busy: false, now, onOpenUrl: none, onCancel: acts.cancel ? none : undefined, onOpenQuestion: acts.question ? none : undefined,
  }));

describe('a one-time request before it starts (MC-446)', () => {
  it('reads as one sentence with its facts, asks nothing it knows, and offers 이대로 시작 / 고치기 / 취소', () => {
    const html = drawDraft(draft());
    expect(html).toContain('금요일 오후 6시까지 swim.example.com/notice에서');
    expect(html).toContain('1시간마다');
    expect(html).toContain('확인하는 컴퓨터');
    expect(html).toContain('늦어질 수 있어요');
    expect(html).not.toContain('data-testid="once-ask"');
    expect(html).toContain('이대로 시작');
    expect(html).toContain('고치기');
    expect(html).toContain('취소');
    expect(html).not.toMatch(/data-testid="once-start"[^>]*disabled/);
  });

  it('asks only the open items, and starts once each is answered', () => {
    const card = draft({ gaps: [{ kind: 'confirmUntil', ask: '‘금요일 저녁’를 12월 18일 금요일 오후 6시까지로 볼까요?', proposed: '2026-12-18 18:00' }] });
    const html = drawDraft(card);
    expect(html.match(/data-testid="once-ask"/g)).toHaveLength(1);
    expect(html).toContain('‘금요일 저녁’');
    expect(html).toContain('value="2026-12-18T18:00"');
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*data-testid="once-start"/);
    expect(onceAnswered(card, form())).toBe(false);
    expect(onceAnswered(card, form({ confirm: true }))).toBe(true);
    expect(onceAnswers(card, form({ confirm: true, url: 'https://other.example.com' }))).toEqual({ confirmUntil: true });

    const open = draft({ gaps: [{ kind: 'url', ask: 'u' }, { kind: 'condition', ask: 'c' }, { kind: 'until', ask: 'w' }] });
    expect(onceAnswered(open, form({ url: 'https://a.example.com', until: '2026-12-18T18:00' }))).toBe(false);
    const filled = form({ url: ' https://a.example.com ', until: '2026-12-18T18:00', words: '신청, 접수' });
    expect(onceAnswers(open, filled)).toEqual({ url: 'https://a.example.com', until: '2026-12-18T18:00', keywords: ['신청', '접수'] });
    expect(onceAnswers(open, form({ anyNew: true }))).toEqual({ anyNew: true });
  });

  it('says why an address that needs a sign-in cannot start, and never starts it', () => {
    const html = drawDraft(draft({ blocked: true, warnings: [en['botOnce.warn.login'], en['botOnce.warn.computer']] }), tEn);
    expect(html).toContain('needs a sign-in');
    expect(html).toContain('RSS');
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*data-testid="once-start"/);
    expect(drawDraft(draft({ looking: true }))).toContain(ko['botOnce.checking']);
  });
});

describe('a waiting request (MC-447)', () => {
  it('says what it waits for, when it looked and will look again, and offers 이 부탁만 취소 and the way back to the question', () => {
    const lines = onceLines(waiting(), tKo, now);
    expect(lines[0]).toBe('swim.example.com/notice의 ‘신청’ 관련 새 글을 기다리고 있어요.');
    expect(lines[1]).toMatch(/15:00에 확인했고 .*16:00에 다시 볼게요/);
    expect(lines[2]).toContain('12월 18일 금요일 오후 6시까지');
    const html = drawWaiting(waiting());
    expect(html).toContain(ko['botOnce.status.watching']);
    expect(html).toContain('이 부탁만 취소');
    expect(html).toContain(ko['botOnce.wait.question']);
    expect(html).toContain('부탁: 수영장 새 신청 글');
    expect(onceLines(waiting({ lastCheck: null }), tKo, now)[1]).toContain('처음 확인할게요');
  });

  it('tells found, cancelled, not found by the deadline and could not check apart', () => {
    const met = waiting({ status: 'met', nextCheck: null, result: { title: '12월 수영 신청 시작', url: 'https://swim.example.com/9', source: 'web:swim', at: '', hash: 'h', to: 'chat' } });
    const metHtml = drawWaiting(met);
    expect(metHtml).toContain('찾았어요: 12월 수영 신청 시작');
    expect(metHtml).toContain(ko['botOnce.wait.toChat']);
    expect(metHtml).toContain(ko['botOnce.wait.source']);
    expect(metHtml).not.toContain('이 부탁만 취소');
    const kept = onceLines({ ...met, result: { ...met.result!, to: 'reports' } }, tKo, now);
    expect(kept).toContain(ko['botOnce.wait.toReports']);
    expect(onceLines(waiting({ status: 'expired' }), tKo, now)).toEqual(['12월 18일 금요일 오후 6시까지 찾지 못했어요.']);
    expect(onceLines(waiting({ status: 'cancelled' }), tKo, now)).toEqual([ko['botOnce.wait.cancelledNote']]);
    const unreachable = onceLines(waiting({ status: 'unreachable', why: 'HTTP 503' }), tKo, now);
    expect(unreachable[1]).toBe('확인하지 못했어요: HTTP 503. 다시 시도할게요.');
    const statuses = ['watching', 'met', 'cancelled', 'expired', 'unreachable'] as const;
    expect(new Set(statuses.map((s) => drawWaiting(waiting({ status: s })).match(/data-testid="once-status">([^<]*)</)![1])).size).toBe(5);
    expect(statuses.filter((s) => onceOpen(waiting({ status: s })))).toEqual(['watching', 'unreachable']);
  });

  it('shows the same card on the bot home, with its cancel', () => {
    const home: BotHomeModel = {
      pane: 'p', handle: 'kong', title: 'kong', agent: 'Claude Code', permission: 'Ask', wide: false, asleep: false, muted: false, paused: false,
      spent: 0, approvals: [], jobs: [], runs: [], once: [waiting()],
    };
    const actions: BotHomeActions = {
      onRun: none, onTurn: none, onEnable: none, onDecide: none, onMute: none, onSleep: none, onResume: none, onSettings: none, onOpenPane: none,
      onOpenUrl: none, onClose: none, onCancelOnce: none, onOpenQuestion: none,
    };
    const html = wrap(tKo, createElement(BotHomeView, { home, note: null, busy: null, actions }));
    expect(html).toContain('data-testid="bot-home-once"');
    expect(html).toContain(ko['botOnce.wait.title']);
    expect(html).toContain('이 부탁만 취소');
    expect(html).toContain(ko['botOnce.wait.question']);
    const gone = wrap(tKo, createElement(BotHomeView, { home: { ...home, once: [waiting({ chatAlive: false })] }, note: null, busy: null, actions }));
    expect(gone).not.toContain(ko['botOnce.wait.question']);
    const without = wrap(tKo, createElement(BotHomeView, { home: { ...home, once: [] }, note: null, busy: null, actions }));
    expect(without).not.toContain('data-testid="bot-home-once"');
  });

  it('keeps card borders even on all four sides', () => {
    expect(onceCss).not.toMatch(/border-left|border-inline-start|inset\s+\d+px\s+0\s+0/);
  });
});
