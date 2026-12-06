import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { translator } from '../i18n/locale';
import { naturalWhen, nextRunWords } from './botTime';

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
