// MC-443: how the phone shows a bot report on the way out: the result that just finished first (even when it says what yesterday's
// said), when it was checked, its source and result links named by what they are, where the rest lives on the computer, and — when
// the computer cannot be reached — when the phone last heard from it. Pure; the words come from the caller's `t`.
import type { MobileBot, MobileBotReport, MobileBotReportItem } from '@/api/types';

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

/** The longest link name a button carries, in characters. */
export const LINK_NAME_CHARS = 40;

/** A report's last activity in milliseconds (its `at`, which a result counted again moves); undefined when unreadable. */
export function activityOf(report: Pick<MobileBotReport, 'at'>): number | undefined {
  const at = Date.parse(report.at);
  return Number.isFinite(at) ? at : undefined;
}

/**
 * The reports by their last activity, the newest first. An older computer lists them by when each was first kept, so a result
 * counted again would stay where it first came; this puts it back on top. Equal or unreadable times keep the computer's order
 * (unreadable ones after the rest).
 */
export function byActivity<T extends Pick<MobileBotReport, 'at'>>(reports: readonly T[]): T[] {
  return reports
    .map((report, index) => ({ report, index, at: activityOf(report) }))
    .sort((a, b) => {
      if (a.at === undefined || b.at === undefined) {
        if (a.at === b.at) return a.index - b.index;
        return a.at === undefined ? 1 : -1;
      }
      return b.at - a.at || a.index - b.index;
    })
    .map(({ report }) => report);
}

/** Whether the report is a new result or the same one again (`repeat` > 1) — apart from whether it waits unread. */
export function resultKind(report: Pick<MobileBotReport, 'repeat'>): 'new' | 'same' {
  return report.repeat > 1 ? 'same' : 'new';
}

function cut(text: string, max: number): string {
  const chars = Array.from(text.trim());
  return chars.length <= max ? chars.join('') : `${chars.slice(0, max - 1).join('')}…`;
}

/** A link's name for its button: the words the bot gave it, or — an address alone — its site (`city.example`). Never empty. */
export function linkName(item: MobileBotReportItem): string {
  const words = item.text.trim();
  if (words && words !== item.url) return cut(words, LINK_NAME_CHARS);
  if (item.url) {
    const site = /^https?:\/\/(?:[^@/?#]*@)?([^/?#:]+)/i.exec(item.url)?.[1];
    if (site) return cut(site.replace(/^www\./i, ''), LINK_NAME_CHARS);
  }
  return cut(words || item.url || '', LINK_NAME_CHARS);
}

/** What a report's items offer: the links that open here (each address once), and the words — some only the computer opens. */
export function reportParts(report: Pick<MobileBotReport, 'items' | 'eventUrl'>): {
  links: { name: string; url: string }[];
  lines: { text: string; onComputer: boolean }[];
  /** The 계기 link when no item already opens the same address. */
  eventUrl?: string;
} {
  const links: { name: string; url: string }[] = [];
  const lines: { text: string; onComputer: boolean }[] = [];
  for (const item of report.items) {
    if (item.url && /^https?:\/\//i.test(item.url)) {
      if (!links.some((link) => link.url === item.url)) links.push({ name: linkName(item), url: item.url });
    } else if (item.text.trim()) {
      lines.push({ text: item.text.trim(), onComputer: item.onComputer === true });
    }
  }
  const eventUrl = report.eventUrl && !links.some((link) => link.url === report.eventUrl) ? report.eventUrl : undefined;
  return eventUrl ? { links, lines, eventUrl } : { links, lines };
}

/**
 * Where the rest of a report (its full answer and result files) lives: in its bot's window the phone can open (`open`), in a window
 * since closed on the computer (`gone`: nothing else is offered in its place), or nowhere to point at (`none`, no window).
 */
export function reportPlace(report: Pick<MobileBotReport, 'pane'>, bots: readonly Pick<MobileBot, 'id'>[]): 'open' | 'gone' | 'none' {
  if (!report.pane) return 'none';
  return bots.some((bot) => bot.id === report.pane) ? 'open' : 'gone';
}

/** A time as a person says it: `오전 10:15` today, else the day before it (`12/15 오후 3:05`). */
export function clockWords(atMs: number, now: number, t: Translate, locale?: string): string {
  const at = new Date(atMs);
  const hour = at.getHours();
  const period = hour < 12 ? t('bot.time.am') : t('bot.time.pm');
  const clock = t('bot.time.clock12', { period, hour: hour % 12 === 0 ? 12 : hour % 12, minute: String(at.getMinutes()).padStart(2, '0') });
  const today = new Date(now);
  const sameDay = at.getFullYear() === today.getFullYear() && at.getMonth() === today.getMonth() && at.getDate() === today.getDate();
  return sameDay ? clock : `${at.toLocaleDateString(locale, { month: 'numeric', day: 'numeric' })} ${clock}`;
}

/**
 * The note while the computer cannot be reached and what is shown is what came last: the computer's name and when it came.
 * Undefined while connected, or when nothing has come yet (the screen says it is loading or failed instead).
 */
export function receivedNote(
  received: number | undefined,
  disconnected: boolean,
  host: string,
  now: number,
  t: Translate,
  locale?: string,
): string | undefined {
  if (!disconnected || received === undefined) return undefined;
  return t('phone.bots.received', { host, time: clockWords(received, now, t, locale) });
}
