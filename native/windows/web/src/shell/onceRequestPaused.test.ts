// MC-447: a one-time request whose watch is off (its trigger turned off, its bot asleep, 모두 멈춤) is never shown as watching: it says
// the watch is off, names no next look, and can still be cancelled.
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import { translator } from '../i18n/locale';
import { onceLines, onceOpen, onceStatusDots, onceStatusKeys, type OnceWaitingCard } from './onceRequestRules';

const tKo = translator([ko]);
const tEn = translator([en]);
const now = new Date(2026, 11, 17, 15, 30);
const card = (over: Partial<OnceWaitingCard> = {}): OnceWaitingCard => ({
  id: 'r1', key: 'w:app:t:once-abc', status: 'paused', place: 'swim.example.com/notice', what: '‘신청’ 관련 새 글',
  url: 'https://swim.example.com/notice', until: new Date(2026, 11, 18, 18, 0).toISOString(), untilWords: '12월 18일 금요일 오후 6시',
  lastCheck: new Date(2026, 11, 17, 15, 0).toISOString(), nextCheck: null,
  question: '수영장 새 신청 글 올라오면 금요일 저녁까지 알려줘', entry: 'e1', pane: 'p', chatAlive: true, askedAt: '2026-12-17T01:00:00Z', ...over,
});

describe('a one-time request whose watch is off (MC-447)', () => {
  it('says its watch is off, never that it watches or when it looks next', () => {
    const lines = onceLines(card(), tKo, now);
    expect(lines[0]).toBe(tKo('botOnce.wait.paused', { place: 'swim.example.com/notice', what: '‘신청’ 관련 새 글' }));
    expect(lines.join('\n')).not.toContain(tKo('botOnce.wait.watching', { place: 'swim.example.com/notice', what: '‘신청’ 관련 새 글' }));
    // Even a next look the host still had is not said while the watch is off.
    const stale = onceLines(card({ nextCheck: new Date(2026, 11, 17, 16, 0).toISOString() }), tKo, now).join('\n');
    expect(stale).not.toMatch(/다음|next/i);
    expect(tKo(onceStatusKeys.paused)).toBe('멈춤');
    expect(tEn(onceStatusKeys.paused)).toBe('Paused');
    expect(onceStatusDots.paused).not.toBe(onceStatusDots.watching);
  });

  it('may still be cancelled', () => {
    expect(onceOpen(card())).toBe(true);
  });
});
