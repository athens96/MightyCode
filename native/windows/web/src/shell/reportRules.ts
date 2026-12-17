// MC-73: the report box's rules, apart from its drawing (ReportBox.tsx): the reports filtered by status and bot, grouped by day
// (today, yesterday, then the date), the ones that need the person first within a day, and a day's ✅ ones folded into one line.

import type { FolderSnapshotSummary } from './botHomeRules';

export type ReportStatus = 'ok' | 'report' | 'needs' | 'failed';

export interface BotReportItem {
  text: string;
  url?: string | null;
}

export interface BotReport {
  id: string;
  handle: string;
  pane?: string | null;
  status: ReportStatus;
  summary: string;
  items: BotReportItem[];
  /** RFC 3339. */
  at: string;
  record?: string | null;
  job?: string | null;
  reason?: string | null;
  costUsd?: number | null;
  seconds?: number | null;
  eventUrl?: string | null;
  read: boolean;
  thumb?: boolean | null;
  /** MC-186: the one-line reason the person gave with 👍/👎. */
  thumbReason?: string | null;
  repeat: number;
  /** MC-90: the diagram's run of its pane the report is about (이동 aims at its request block). */
  run?: string | null;
  /** MC-179: non-Git folder snapshot changes & revert metadata. */
  snapshot?: FolderSnapshotSummary | null;
}

export type ReportFilter = 'all' | ReportStatus;

export const statusMarks: Record<ReportStatus, string> = { ok: '✅', report: '📝', needs: '⚠️', failed: '❌' };
/** The order within a day: what needs the person, what failed, what reports, then the quiet ones. */
const rank: Record<ReportStatus, number> = { needs: 0, failed: 1, report: 2, ok: 3 };

export function filterReports(reports: readonly BotReport[], filter: ReportFilter, handle: string | null): BotReport[] {
  return reports.filter((r) => (filter === 'all' || r.status === filter) && (handle === null || r.handle === handle));
}

/** How many of each status, for the filter chips. */
export function statusCounts(reports: readonly BotReport[]): Record<ReportStatus, number> {
  const counts: Record<ReportStatus, number> = { ok: 0, report: 0, needs: 0, failed: 0 };
  for (const r of reports) counts[r.status] += 1;
  return counts;
}

/** A day's key: `today`, `yesterday`, else the local date (`YYYY-MM-DD`). */
export function dayKey(at: string, now: Date): string {
  const when = new Date(at);
  const local = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (local(when) === local(now)) return 'today';
  if (local(when) === local(yesterday)) return 'yesterday';
  return local(when);
}

export interface ReportDay {
  key: string;
  /** The reports to show as cards, the ones that need the person first. */
  shown: BotReport[];
  /** The day's ✅ ones, folded into one line (shown as cards when the filter asks for them). */
  quiet: BotReport[];
}

/** The reports by day, newest day first; within a day by status then newest first; ✅ folded unless `unfold`. */
export function groupByDay(reports: readonly BotReport[], now: Date, unfold: boolean): ReportDay[] {
  const days = new Map<string, BotReport[]>();
  for (const r of [...reports].sort((a, b) => b.at.localeCompare(a.at))) {
    const key = dayKey(r.at, now);
    days.set(key, [...(days.get(key) ?? []), r]);
  }
  return [...days.entries()].map(([key, list]) => {
    const sorted = [...list].sort((a, b) => rank[a.status] - rank[b.status] || b.at.localeCompare(a.at));
    return unfold ? { key, shown: sorted, quiet: [] } : { key, shown: sorted.filter((r) => r.status !== 'ok'), quiet: sorted.filter((r) => r.status === 'ok') };
  });
}

/** The clock time of a report (`HH:MM`). */
export function clockOf(at: string): string {
  const d = new Date(at);
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
}

/** A run's length in words: `2분 14초`-like, from the given unit words. */
export function lengthWords(seconds: number, minute: (n: number) => string, second: (n: number) => string): string {
  const m = Math.floor(seconds / 60);
  const s = seconds % 60;
  return m > 0 ? `${minute(m)} ${second(s)}` : second(s);
}

/** MC-90: a general notice of the 알림 함: a workspace run that finished (the host's notices.rs). */
export type NoticeStatus = 'ok' | 'failed';

export interface Notice {
  id: string;
  pane: string;
  workspaceId?: string | null;
  workspace: string;
  /** The pane's title. */
  title: string;
  status: NoticeStatus;
  summary: string;
  request?: string | null;
  run?: string | null;
  /** RFC 3339. */
  at: string;
  seconds?: number | null;
  read: boolean;
}

export type NoticeFilter = 'all' | NoticeStatus;
/** MC-97: `events` is the 이벤트 tab (the event inbox, eventRules.ts). */
export type NoticeTab = 'general' | 'bots' | 'events';

export const noticeMarks: Record<NoticeStatus, string> = { ok: '✅', failed: '❌' };

/** The notices of a filter, by day (today, yesterday, then the date), newest day first and newest first within it. */
export function noticeDays(notices: readonly Notice[], filter: NoticeFilter, now: Date): { key: string; notices: Notice[] }[] {
  const days = new Map<string, Notice[]>();
  for (const n of [...notices].filter((n) => filter === 'all' || n.status === filter).sort((a, b) => b.at.localeCompare(a.at))) {
    const key = dayKey(n.at, now);
    days.set(key, [...(days.get(key) ?? []), n]);
  }
  return [...days.entries()].map(([key, list]) => ({ key, notices: list }));
}

/** How many notices of each status, for the filter chips. */
export function noticeCounts(notices: readonly Notice[]): Record<NoticeStatus, number> {
  return { ok: notices.filter((n) => n.status === 'ok').length, failed: notices.filter((n) => n.status === 'failed').length };
}

/** The tab the bell opens on: the general notices, unless only the bots' reports wait unread. */
export function openingTab(noticesUnread: number, reportsUnread: number): NoticeTab {
  return noticesUnread === 0 && reportsUnread > 0 ? 'bots' : 'general';
}

/** MC-439: a day's reports that say the same (the same bot, job, status, summary and items), shown under one line. Each keeps its
 *  own card (its run, result, rating, 다시 실행 and revert); the line itself runs nothing. */
export interface SameResults {
  key: string;
  job: string;
  /** The first of them as listed (the newest). */
  first: BotReport;
  reports: BotReport[];
}

function sameKey(r: BotReport): string {
  return JSON.stringify([r.handle, r.job ?? '', r.status, r.summary, r.items.map((i) => [i.text, i.url ?? ''])]);
}

/** The reports in their order, the 📝 ones saying the same as another folded where the first of them stands. What needs the person
 *  and what failed stay one card each, so each is seen and answered on its own. */
export function foldSameResults(reports: readonly BotReport[]): (BotReport | SameResults)[] {
  const groups = new Map<string, BotReport[]>();
  for (const r of reports) {
    if (r.status !== 'report') continue;
    const key = sameKey(r);
    groups.set(key, [...(groups.get(key) ?? []), r]);
  }
  const out: (BotReport | SameResults)[] = [];
  const placed = new Set<string>();
  for (const r of reports) {
    const list = r.status === 'report' ? groups.get(sameKey(r)) ?? [] : [];
    const [first] = list;
    if (!first || list.length < 2) {
      out.push(r);
      continue;
    }
    const key = 'same:' + first.id;
    if (placed.has(key)) continue;
    placed.add(key);
    out.push({ key, job: r.job ?? '', first, reports: list });
  }
  return out;
}

export function isSameResults(entry: BotReport | SameResults): entry is SameResults {
  return 'reports' in entry;
}

/** MC-441: what a 다시 실행 would start, as the host says before it does (bot_home.rs `botReportRerunPreview`). */
export interface RerunPreview {
  name: string;
  workspace?: string | null;
  folder?: string | null;
  what: string;
  /** A trigger's run: what it was about. */
  subject?: string | null;
  firedAt?: string | null;
  /** Nothing changed since that run. */
  same: boolean;
  /** What changed (it may still run, as the job is now). */
  changes: string[];
  /** What stops it now (it must not run until fixed). */
  blocked: string[];
  /** MC-441: the version of the job this preview showed; the yes carries it back so a job changed meanwhile is refused. */
  version?: string | null;
  error?: string;
}

/** MC-441: the confirm button's words: the same conditions, or the job as it is now; none while something blocks it. */
export function rerunChoice(preview: RerunPreview): 'bot.report.rerunSame' | 'bot.report.rerunNow' | null {
  if (preview.blocked.length > 0) return null;
  return preview.same ? 'bot.report.rerunSame' : 'bot.report.rerunNow';
}

/** MC-441: what the yes to a 다시 실행 preview sends: its own arguments and the version of the job the preview showed, so the host
 *  refuses a job that changed while the check was open instead of running what the person did not see. */
export function rerunConfirmArgs<T extends object>(args: T, preview: Pick<RerunPreview, 'version'>): T & { version?: string } {
  return preview.version ? { ...args, version: preview.version } : { ...args };
}
