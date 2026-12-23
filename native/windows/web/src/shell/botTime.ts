// MC-64: how the sidebar 봇 group words a bot's next scheduled run.

let clock: () => Date = () => new Date();
/** MC-522: another clock to say times by: the web client's, set to the computer it shows. */
export function setBotClock(now: () => Date) {
  clock = now;
}
/** Now, on the clock the bots' times are said by. */
export function botNow(): Date {
  return clock();
}

/** MC-64: a bot's next run as its row shows it: the time today, else the month-day and time; none when not set or unreadable. */
export function nextRunWords(at: string | undefined, now: Date = botNow()): string | undefined {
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
export function naturalWhen(at: string | null | undefined, t: Say, now: Date = botNow(), language?: string): string | undefined {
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

const WEEK_ORDER = [1, 2, 3, 4, 5, 6, 0] as const;
const DAY_KEYS = [
  'bot.wizard.day.0',
  'bot.wizard.day.1',
  'bot.wizard.day.2',
  'bot.wizard.day.3',
  'bot.wizard.day.4',
  'bot.wizard.day.5',
  'bot.wizard.day.6',
] as const;

const CRON_MACROS: Record<string, string> = {
  '@daily': '0 0 * * *',
  '@midnight': '0 0 * * *',
  '@hourly': '0 * * * *',
  '@weekly': '0 0 * * 0',
  '@monthly': '0 0 1 * *',
};

function intIn(raw: string, min: number, max: number): number | null {
  if (!/^\d+$/.test(raw)) return null;
  const n = Number(raw);
  return n >= min && n <= max ? n : null;
}

function parseCronDays(field: string): number[] | null {
  if (field === '*') return [0, 1, 2, 3, 4, 5, 6];
  const days = new Set<number>();
  for (const part of field.split(',')) {
    const [a, b] = part.split('-');
    const from = intIn(a ?? '', 0, 7);
    const to = b === undefined ? from : intIn(b, 0, 7);
    if (from === null || to === null || to < from) return null;
    for (let d = from; d <= to; d += 1) days.add(d % 7);
  }
  return [...days].sort((x, y) => x - y);
}

function daySetKind(days: readonly number[]): 'everyday' | 'weekdays' | 'weekend' | 'custom' {
  const key = [...new Set(days)].sort((a, b) => a - b).join(',');
  if (key === '0,1,2,3,4,5,6') return 'everyday';
  if (key === '1,2,3,4,5') return 'weekdays';
  if (key === '0,6') return 'weekend';
  return 'custom';
}

function formatDaysList(days: readonly number[], t: Say): string {
  return WEEK_ORDER.filter((d) => days.includes(d)).map((d) => t(DAY_KEYS[d])).join(', ');
}

/** MC-176: formats a 24-hour clock time in locale-aware 12-hour words (e.g. `오전 9:00`, `9:00 AM`, `午前9:00`, `上午9:00`). */
export function formatReadableClock(hour: number, minute: number, t: Say): string {
  const period = hour < 12 ? t('bot.time.am') : t('bot.time.pm');
  const h12 = hour % 12 === 0 ? 12 : hour % 12;
  const mm = String(minute).padStart(2, '0');
  return t('bot.time.clock12', { period, hour: h12, minute: mm });
}

/**
 * MC-176: turns a cron line (or `@daily`/`@hourly`/`@weekly`/`@monthly` macro) into readable plain words across all 4 languages
 * (daily, weekdays, weekends, weekly, minute/hour intervals, monthly), falling back to the raw expression for complex schedules.
 */
export function scheduleWords(raw: string | null | undefined, t: Say): string {
  const trimmed = raw?.trim() ?? '';
  if (!trimmed) return '';
  const normalized = CRON_MACROS[trimmed.toLowerCase()] ?? trimmed;
  const fields = normalized.split(/\s+/);
  if (fields.length !== 5) return trimmed;
  const [minField = '', hourField = '', domField = '', monField = '', dowField = ''] = fields;
  if (monField !== '*') return trimmed;

  // Monthly on a specific day of month (`M H DOM * *`).
  if (domField !== '*' && dowField === '*') {
    const minute = intIn(minField, 0, 59);
    const hour = intIn(hourField, 0, 23);
    const day = intIn(domField, 1, 31);
    if (minute !== null && hour !== null && day !== null) {
      return t('bot.schedule.monthly', { day, time: formatReadableClock(hour, minute, t) });
    }
    return trimmed;
  }
  if (domField !== '*') return trimmed;

  const days = parseCronDays(dowField);
  if (!days || days.length === 0) return trimmed;
  const kind = daySetKind(days);

  // Minute interval (`*/N * * * D` or `*/N H1-H2 * * D`).
  const minStep = /^\*\/(\d+)$/.exec(minField);
  if (minStep) {
    const minutes = intIn(minStep[1] ?? '', 1, 60);
    if (minutes === null) return trimmed;
    if (hourField === '*') {
      if (kind === 'everyday') return t('bot.schedule.everyMinutes', { minutes });
      const daysLabel = kind === 'weekdays' ? t('bot.wizard.time.weekdays') : kind === 'weekend' ? t('bot.wizard.time.weekend') : formatDaysList(days, t);
      return t('bot.schedule.everyMinutesDays', { days: daysLabel, minutes });
    }
    const range = /^(\d+)-(\d+)$/.exec(hourField);
    if (range) {
      const from = intIn(range[1] ?? '', 0, 23);
      const to = intIn(range[2] ?? '', 0, 23);
      if (from !== null && to !== null && from <= to) {
        const daysLabel = kind === 'everyday'
          ? t('bot.wizard.time.everyday')
          : kind === 'weekdays'
            ? t('bot.wizard.time.weekdays')
            : kind === 'weekend'
              ? t('bot.wizard.time.weekend')
              : formatDaysList(days, t);
        return t('bot.wizard.time.every', { days: daysLabel, from, to, minutes });
      }
    }
    return trimmed;
  }

  // Hourly or every N hours (`0 * * * *`, `15 * * * *`, `0 */2 * * *`).
  const minute = intIn(minField, 0, 59);
  if (minute !== null && hourField === '*' && kind === 'everyday') {
    return minute === 0 ? t('bot.schedule.hourly') : t('bot.schedule.hourlyAt', { minute: String(minute).padStart(2, '0') });
  }
  const hourStep = /^\*\/(\d+)$/.exec(hourField);
  if (minute === 0 && hourStep && kind === 'everyday') {
    const hours = intIn(hourStep[1] ?? '', 1, 23);
    if (hours !== null) return t('bot.schedule.everyHours', { hours });
  }

  // Fixed clock time on everyday / weekdays / weekend / specific days (`M H * * D`).
  const hour = intIn(hourField, 0, 23);
  if (minute !== null && hour !== null) {
    const time = formatReadableClock(hour, minute, t);
    if (kind === 'everyday') return t('bot.schedule.daily', { time });
    if (kind === 'weekdays') return t('bot.schedule.weekdays', { time });
    if (kind === 'weekend') return t('bot.schedule.weekend', { time });
    return t('bot.schedule.weekly', { days: formatDaysList(days, t), time });
  }

  return trimmed;
}
