// MC-445: a job's looks on the bot home (bot_home.rs `checks`, automation/checks.rs): the last look that went through, the times it
// could not look (the app closed, the target not reached, an empty answer), and its check history. A day with no notice says which of
// the two it was. Reading these runs nothing; 지금 실행 runs the job.
import { nextRunWords } from './botTime';

/** What one look came to. An empty answer is `noAnswer`, never `nothingNew`. */
export type CheckKind = 'nothingNew' | 'found' | 'noAnswer' | 'unreachable' | 'overBudget' | 'paused' | 'missed' | 'failed';

export interface CheckEntry {
  kind: CheckKind;
  /** RFC 3339: when it looked; for a missed one, when it was due. */
  at: string;
  /** RFC 3339: the start of the window it stands for, when known. */
  since?: string | null;
  record?: string | null;
  /** How many alike looks in a row it stands for. */
  times: number;
  /** The person asked for it (지금 실행, 다시 실행). */
  byHand?: boolean;
  told?: boolean;
}

/** A time it could not look in. `count` is null when not known (a closed app's missed fires). */
export interface CheckWindow {
  kind: CheckKind;
  from?: string | null;
  to: string;
  count?: number | null;
}

export interface JobChecks {
  lastChecked?: CheckEntry | null;
  missed: CheckWindow[];
  log: CheckEntry[];
}

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

export const checkKindKeys: Record<CheckKind, string> = {
  nothingNew: 'botHome.check.kind.nothingNew',
  found: 'botHome.check.kind.found',
  noAnswer: 'botHome.check.kind.noAnswer',
  unreachable: 'botHome.check.kind.unreachable',
  overBudget: 'botHome.check.kind.overBudget',
  paused: 'botHome.check.kind.paused',
  missed: 'botHome.check.kind.missed',
  failed: 'botHome.check.kind.failed',
};

/** The dot of a look's outcome: through (done), could not look (wait), failed (err), held by a budget or the person (idle). */
export const checkDots: Record<CheckKind, string> = {
  nothingNew: 'dot-done', found: 'dot-done', noAnswer: 'dot-wait', unreachable: 'dot-wait', missed: 'dot-wait', failed: 'dot-err',
  overBudget: 'dot-idle', paused: 'dot-idle',
};

/** A past time as a person says it: `today 09:00`, `yesterday 18:00`, else the month-day and time. */
export function pastWhen(at: string, t: Translate, now: Date = new Date()): string {
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return at;
  const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  const back = Math.round((day(now) - day(when)) / 86_400_000);
  const time = String(when.getHours()).padStart(2, '0') + ':' + String(when.getMinutes()).padStart(2, '0');
  if (back === 0) return t('bot.time.today', { time });
  if (back === 1) return t('botHome.check.yesterday', { time });
  return nextRunWords(at, now) ?? at;
}

/** The last look that went through, in one sentence; that there was none yet when it has looked at all; nothing before its first look. */
export function lastCheckLine(checks: JobChecks, t: Translate, now: Date = new Date()): string | null {
  const last = checks.lastChecked;
  if (last) return t(last.kind === 'found' ? 'botHome.check.last.found' : 'botHome.check.last.nothingNew', { at: pastWhen(last.at, t, now) });
  return checks.log.length > 0 ? t('botHome.check.none') : null;
}

/** A time it could not look in: when (a range when its start is known), why, and how many looks only when that is known. */
export function windowLine(w: CheckWindow, t: Translate, now: Date = new Date()): string {
  const to = pastWhen(w.to, t, now);
  const from = w.from ? pastWhen(w.from, t, now) : null;
  const when = from && from !== to ? t('checks.window.range', { from, to }) : to;
  const key = w.kind === 'missed' ? 'checks.window.missed' : w.kind === 'noAnswer' ? 'checks.window.noAnswer' : 'checks.window.unreachable';
  const count = typeof w.count === 'number' && w.count > 1 ? ' ' + t('checks.window.count', { count: w.count }) : '';
  return t(key, { when }) + count;
}

/** One line of the check history: when, what it came to (how many alike), and whether the person asked for it. */
export function checkLogLine(entry: CheckEntry, t: Translate, now: Date = new Date()): string {
  const word = t(checkKindKeys[entry.kind]) + (entry.times > 1 ? ` ×${entry.times}` : '');
  return [pastWhen(entry.at, t, now), word, entry.byHand ? t('botHome.check.byHand') : ''].filter(Boolean).join(' · ');
}
