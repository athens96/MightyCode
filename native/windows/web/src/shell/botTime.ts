// MC-64: how the sidebar 봇 group words a bot's next scheduled run.

/** MC-64: a bot's next run as its row shows it: the time today, else the month-day and time; none when not set or unreadable. */
export function nextRunWords(at: string | undefined, now: Date = new Date()): string | undefined {
  if (!at) return undefined;
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return undefined;
  const two = (n: number) => String(n).padStart(2, '0');
  const time = two(when.getHours()) + ':' + two(when.getMinutes());
  const today = when.getFullYear() === now.getFullYear() && when.getMonth() === now.getMonth() && when.getDate() === now.getDate();
  return today ? time : two(when.getMonth() + 1) + '-' + two(when.getDate()) + ' ' + time;
}

type Say = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

/** The calendar day `when` is, counted from `now`'s (0 today, 1 tomorrow). */
function daysFrom(now: Date, when: Date): number {
  const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  return Math.round((day(when) - day(now)) / 86_400_000);
}

/**
 * MC-183: a time as a person would say it: `today 09:00`, `tomorrow 09:00`, the weekday and time within the week (`Monday 09:00`),
 * else the month-day and time. The weekday is written in the page's language. None when not set or unreadable.
 */
export function naturalWhen(at: string | null | undefined, t: Say, now: Date = new Date(), language?: string): string | undefined {
  if (!at) return undefined;
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return undefined;
  const two = (n: number) => String(n).padStart(2, '0');
  const time = two(when.getHours()) + ':' + two(when.getMinutes());
  const ahead = daysFrom(now, when);
  if (ahead === 0) return t('bot.time.today', { time });
  if (ahead === 1) return t('bot.time.tomorrow', { time });
  if (ahead > 1 && ahead < 7) {
    const lang = language ?? (typeof document !== 'undefined' && document.documentElement.lang ? document.documentElement.lang : 'en');
    return t('bot.time.weekday', { day: new Intl.DateTimeFormat(lang, { weekday: 'long' }).format(when), time });
  }
  return two(when.getMonth() + 1) + '-' + two(when.getDate()) + ' ' + time;
}
