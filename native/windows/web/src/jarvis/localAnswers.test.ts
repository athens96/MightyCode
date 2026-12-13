import { expect, it } from 'vitest';
import ko from '@locales/ko.json';
import en from '@locales/en.json';
import ja from '@locales/ja.json';
import zh from '@locales/zh.json';
import { translator } from '../i18n/locale';
import { localTopic, playback, stripWakeWord } from './localAnswers';

const t = translator([ko]);

it('keeps all localized quick questions on the device', () => {
  for (const strings of [ko, en, ja, zh]) {
    expect(localTopic(strings['jarvis.ask.qMedia'])).toBe('media');
    expect(localTopic(strings['jarvis.ask.qNext'])).toBe('next');
    expect(localTopic(strings['jarvis.ask.qRemaining'], 'media')).toBe('media');
  }
});

it.each([
  ['자비스야, 지금 쿠팡플레이에서 나오는 내용은?', 'media'],
  ['지금 쿠팡 플레이에서 뭐 보고 있어?', 'media'],
  ['지금 나오는 노래 제목 알려줘', 'media'],
  ['지금 영상이 얼마나 남았어?', 'media'],
  ['지금 뭐가 나와?', 'media'],
  ['What is playing now?', 'media'],
  ['자비스, 지금 몇 시야?', 'clock'],
  ['오늘 무슨 요일이야?', 'date'],
  ['지금 상황 브리핑해줘', 'brief'],
  ['내 맥 상태 어때?', 'brief'],
  ['배터리 얼마나 남았어?', 'battery'],
  ['시피유 사용률은?', 'cpu'],
  ['메모리는?', 'memory'],
  ['디스크 여유 공간 알려줘', 'disk'],
  ['맥 켜진 지 얼마나 됐어?', 'uptime'],
  ['지금 작업 상태 알려줘', 'work'],
  ['다음 일정은 언제야?', 'next'],
  ['다시 말해 줘.', 'repeat'],
  ['그만', 'cancel'],
  ['뭐 할 수 있어?', 'help'],
  ['이거 배포해 줘', 'action'],
  ['/run build', 'action'],
  ['쿠팡플레이 요금이 얼마야?', undefined],
  ['지금 나오는 영화 추천해 줘', undefined],
  ['CPU란 무엇인가요?', undefined],
  ['내 맥에서 메모리를 어떻게 교체해?', undefined],
  ['파이썬으로 지금 시간을 출력하는 방법은?', undefined],
  ['What is a CPU?', undefined],
  ['내일 몇 시에 비가 와?', undefined],
  ['요즘 어떤 음악이 인기야?', undefined],
])('routes %s', (question, expected) => {
  expect(localTopic(question!)).toBe(expected);
});

it('uses the previous local question only for short follow-ups', () => {
  expect(stripWakeWord('자비스야, 고래는 어떻게 자?')).toBe('고래는 어떻게 자?');
  expect(localTopic('제목은?', 'media')).toBe('media');
  expect(localTopic('제목은?', 'brief')).toBeUndefined();
  expect(localTopic('얼마나 남았어?', 'disk')).toBe('disk');
  expect(localTopic('얼마나 남았어?', 'battery')).toBe('battery');
  expect(localTopic('얼마나 남았어?', 'media')).toBe('media');
});

it('answers the Coupang Play question without inventing a programme or episode', () => {
  const question = '지금 쿠팡플레이에서 나오는 내용은?';
  const data = { supported: true, appName: 'Google Chrome', title: '쿠팡플레이', playing: false,
    elapsedSeconds: 3237.9, durationSeconds: 4300.295 };
  const text = playback(t, data, question);
  expect(text).toContain('쿠팡플레이');
  expect(text).toContain('일시정지');
  expect(text).toContain('53분 58초');
  expect(text).toContain('17분 42초');
  expect(playback(t, data, '얼마나 남았어?')).toBe('17분 42초 남았어요.');
  expect(playback(t, data, '제목이 뭔데?')).toBe(ko['jarvis.ask.missingTitle']);
  expect(playback(t, { ...data, durationSeconds: null }, '몇 분 남았어?')).toBe(ko['jarvis.ask.noRemaining']);
  expect(text).toContain(ko['jarvis.ask.missingTitle']);
  expect(playback(t, { ...data, title: 'Another player' }, question)).toBe(ko['jarvis.ask.noCoupang']);
});

it('never treats a missing or invalid measurement as a known duration or state', () => {
  expect(playback(t, null, '')).toBe(ko['jarvis.ask.mediaUnavailable']);
  expect(playback(t, { supported: true }, '')).toBe(ko['jarvis.ask.noMedia']);
  const data = { supported: true, title: 'Album', artist: 'Artist', playing: true };
  expect(playback(t, data, '')).toContain('Album · Artist');
  expect(playback(t, { ...data, elapsedSeconds: 111, durationSeconds: 50 }, '')).not.toContain('남았');
  expect(playback(t, { ...data, elapsedSeconds: NaN, durationSeconds: Infinity }, '')).not.toContain('NaN');
  expect(playback(t, { ...data, title: '/Users/me/movie', artist: 'https://example.org' }, '')).not.toMatch(/Users|example/);
});

it('sends questions about other products to the chosen agent, not this Mac readings', () => {
  for (const q of ['How much disk space does Xcode need?', 'How much battery does the iPhone 16 have?',
    'How much memory does Chrome use?', '아이폰 배터리 용량은 얼마야?', 'What is the uptime of AWS?']) {
    expect(localTopic(q), q).toBeUndefined();
  }
  expect(localTopic('배터리 얼마나 남았어?')).toBe('battery');
  expect(localTopic('디스크')).toBe('disk');
  expect(localTopic('How much memory is left?')).toBe('memory');
});
