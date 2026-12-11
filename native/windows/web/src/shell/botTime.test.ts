import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import ja from '@locales/ja.json';
import ko from '@locales/ko.json';
import zh from '@locales/zh.json';
import { translator } from '../i18n/locale';
import { naturalWhen, nextRunWords, scheduleWords } from './botTime';

describe('nextRunWords (MC-64)', () => {
  const now = new Date(2026, 10, 25, 8, 0);
  it('shows the time today and the month-day and time on another day', () => {
    expect(nextRunWords(new Date(2026, 10, 25, 9, 5).toISOString(), now)).toBe('09:05');
    expect(nextRunWords(new Date(2026, 10, 26, 21, 30).toISOString(), now)).toBe('11-26 21:30');
  });
  it('shows nothing without a readable time', () => {
    expect(nextRunWords(undefined, now)).toBeUndefined();
    expect(nextRunWords('soon', now)).toBeUndefined();
  });
});

describe('naturalWhen (MC-183)', () => {
  const t = translator([en]);
  const now = new Date(2026, 10, 25, 8, 0);
  it('says today, tomorrow and the weekday as a person would', () => {
    expect(naturalWhen(new Date(2026, 10, 25, 9, 5).toISOString(), t, now, 'en')).toBe('today 09:05');
    expect(naturalWhen(new Date(2026, 10, 26, 9, 0).toISOString(), t, now, 'en')).toBe('tomorrow 09:00');
    expect(naturalWhen(new Date(2026, 10, 28, 9, 0).toISOString(), t, now, 'en')).toBe('Saturday 09:00');
    expect(naturalWhen(new Date(2026, 11, 20, 21, 30).toISOString(), t, now, 'en')).toBe('12-20 21:30');
  });
  it('shows nothing without a readable time', () => {
    expect(naturalWhen(undefined, t, now)).toBeUndefined();
    expect(naturalWhen('soon', t, now)).toBeUndefined();
  });
});

describe('scheduleWords (MC-176)', () => {
  const locales = {
    ko: translator([ko as Record<string, string>]),
    en: translator([en as Record<string, string>]),
    ja: translator([ja as Record<string, string>]),
    zh: translator([zh as Record<string, string>]),
  };

  it('formats daily, weekdays, weekend, weekly, monthly, hourly, interval and macros in all 4 languages', () => {
    expect(scheduleWords('0 9 * * *', locales.ko)).toBe('매일 오전 9:00');
    expect(scheduleWords('0 9 * * 1-5', locales.ko)).toBe('평일 오전 9:00');
    expect(scheduleWords('30 18 * * 0,6', locales.ko)).toBe('주말 오후 6:30');
    expect(scheduleWords('0 18 * * 5', locales.ko)).toBe('매주 금 오후 6:00');
    expect(scheduleWords('30 8 * * 1,3,5', locales.ko)).toBe('매주 월, 수, 금 오전 8:30');
    expect(scheduleWords('*/15 * * * *', locales.ko)).toBe('15분마다');
    expect(scheduleWords('*/10 * * * 1-5', locales.ko)).toBe('평일 10분마다');
    expect(scheduleWords('*/30 9-19 * * 1-5', locales.ko)).toContain('30');
    expect(scheduleWords('0 * * * *', locales.ko)).toBe('매시간');
    expect(scheduleWords('15 * * * *', locales.ko)).toBe('매시간 15분');
    expect(scheduleWords('0 */2 * * *', locales.ko)).toBe('2시간마다');
    expect(scheduleWords('0 9 1 * *', locales.ko)).toBe('매달 1일 오전 9:00');
    expect(scheduleWords('@daily', locales.ko)).toBe('매일 오전 12:00');

    expect(scheduleWords('0 9 * * *', locales.en)).toBe('Every day at 9:00 AM');
    expect(scheduleWords('0 9 * * 1-5', locales.en)).toBe('Weekdays at 9:00 AM');
    expect(scheduleWords('0 18 * * 5', locales.en)).toBe('Every Fri at 6:00 PM');
    expect(scheduleWords('*/15 * * * *', locales.en)).toBe('Every 15 min');

    expect(scheduleWords('0 9 * * 1-5', locales.ja)).toBe('平日 午前9:00');
    expect(scheduleWords('0 9 * * *', locales.ja)).toBe('毎日 午前9:00');
    expect(scheduleWords('*/15 * * * *', locales.ja)).toBe('15分ごと');

    expect(scheduleWords('0 9 * * 1-5', locales.zh)).toBe('工作日 上午9:00');
    expect(scheduleWords('0 9 * * *', locales.zh)).toBe('每天 上午9:00');
    expect(scheduleWords('*/15 * * * *', locales.zh)).toBe('每15分钟');

    // No raw locale keys ever leak across any language.
    for (const t of Object.values(locales)) {
      for (const expr of ['0 9 * * *', '0 9 * * 1-5', '0 10 * * 0,6', '0 18 * * 5', '*/15 * * * *', '0 * * * *', '0 */3 * * *', '0 9 1 * *', '@weekly']) {
        const out = scheduleWords(expr, t);
        expect(out.length).toBeGreaterThan(0);
        expect(out).not.toMatch(/bot\.schedule\.|bot\.time\.|bot\.wizard\./);
      }
    }
  });

  it('falls back cleanly to raw text for complex cron or RRULE expressions', () => {
    expect(scheduleWords('0 9 1 1,6 *', locales.en)).toBe('0 9 1 1,6 *');
    expect(scheduleWords('FREQ=WEEKLY;BYDAY=MO', locales.ko)).toBe('FREQ=WEEKLY;BYDAY=MO');
    expect(scheduleWords('', locales.en)).toBe('');
    expect(scheduleWords(null, locales.en)).toBe('');
  });
});
