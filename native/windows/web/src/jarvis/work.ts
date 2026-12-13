import type { PaneInfo, SidebarBot } from '../shell/types';
import type { RunSession } from '../store/models';

export type Scope = 'all' | 'working' | 'attention' | 'recent';

export interface WorkItem {
  pane: PaneInfo;
  section: Exclude<Scope, 'all'>;
  time: number;
}

const order = { attention: 0, working: 1, recent: 2 };

function sectionOf(pane: PaneInfo): WorkItem['section'] {
  if (pane.attention || pane.waiting > 0 || pane.tone === 'wait') return 'attention';
  return pane.tone === 'run' ? 'working' : 'recent';
}

/** A waiting agent is counted once. Use the host's presentation, never scan the conversation for keywords. */
export function workList(panes: readonly PaneInfo[], sessions: readonly RunSession[], approvals = 0) {
  const byId = new Map(sessions.map(s => [s.id, s]));
  const items: WorkItem[] = [];
  const counts = { attention: approvals, working: 0, recent: 0, all: approvals };
  for (const pane of panes) {
    const session = byId.get(pane.id);
    if (!session || (pane.kind !== 'claude' && pane.kind !== 'shell' && !pane.attention)) continue;
    const section = sectionOf(pane);
    const timing = session.runTiming;
    const time = Date.parse(timing?.finishedAt ?? timing?.startedAt ?? session.logs.at(-1)?.timestamp ?? session.createdAt);
    items.push({ pane, section, time: Number.isFinite(time) ? time : 0 });
    counts[section]++;
    counts.all++;
  }
  items.sort((a, b) => order[a.section] - order[b.section] || b.time - a.time);
  return { items, counts, approvals };
}

export function nextJobs(bots: readonly SidebarBot[], now: number) {
  return bots
    .filter(bot => !bot.asleep && bot.nextRun && Date.parse(bot.nextRun) >= now)
    .sort((a, b) => Date.parse(a.nextRun!) - Date.parse(b.nextRun!))
    .slice(0, 3);
}

export function localClock(date: Date) {
  return [date.getHours(), date.getMinutes(), date.getSeconds()].map(part => String(part).padStart(2, '0'));
}
