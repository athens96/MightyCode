// MC-585: the work of every workspace by where it stands, for 작업 현황 and the sidebar's 지금 list: what needs the person, what is under
// way, what ended today, and the panes at rest. A pane is in one place only; a loop's pane goes where its loop is, for it stands still
// between two rounds of a loop that runs.
import type { Translate } from '../i18n/locale';
import { activeLoopForPane, drivenMinutes, formatMinutes, loopRowText } from '../loops/model';
import type { LoopRecord } from '../loops/types';
import { desktopWork } from '../review/waiting';
import type { DashboardModel, PaneInfo, ShellModel } from '../shell/types';

export type NowState = 'check' | 'running' | 'ended' | 'rest';

/** A pane, the loop that drives it, or a loop whose pane is gone. */
export interface NowRow {
  key: string;
  pane?: PaneInfo;
  loop?: LoopRecord;
}

export interface EndedRow extends NowRow {
  pane: PaneInfo;
  age: string;
  result?: string;
}

export interface NowGroups {
  /** The panes with a question or a permission request. */
  waiting: PaneInfo[];
  /** The runs that failed today, not looked at yet, and the loops that paused. */
  stuck: NowRow[];
  running: NowRow[];
  /** Filled only while 작업 현황 shows (the host sends it then). */
  ended: EndedRow[];
  rest: PaneInfo[];
}

/** Each pane's failure the person has looked at, by when it failed. */
export type SeenFailures = Readonly<Record<string, number>>;

// The host's is_counted: these say nothing of work.
const uncounted = new Set(['files', 'workmap', 'agent-terminal']);

export function nowGroups(shell: ShellModel | null, loops: readonly LoopRecord[], seen: SeenFailures): NowGroups {
  const { waiting, offline } = desktopWork(shell);
  const groups: NowGroups = { waiting, stuck: [], running: [], ended: [], rest: [] };
  const asked = new Set(waiting.map((pane) => pane.id));
  const ended = new Map((shell?.dashboard?.ended ?? []).map((entry) => [entry.id, entry]));
  const placed = new Set<string>();
  for (const pane of shell?.panes ?? []) {
    if (uncounted.has(pane.kind)) continue;
    placed.add(pane.id);
    if (asked.has(pane.id)) continue;
    // What a computer out of reach said last is not what it does now.
    if (offline.has(pane.workspaceId)) { groups.rest.push(pane); continue; }
    const loop = activeLoopForPane(loops, pane.id);
    if (loop?.state === 'paused') groups.stuck.push({ key: pane.id, pane, loop });
    else if (loop || pane.now || pane.tone === 'run') groups.running.push({ key: pane.id, pane, loop });
    else if (pane.failedAt !== undefined && seen[pane.id] !== pane.failedAt) groups.stuck.push({ key: pane.id, pane });
    else {
      const entry = ended.get(pane.id);
      if (entry) groups.ended.push({ key: pane.id, pane, age: entry.age, result: entry.result });
      else groups.rest.push(pane);
    }
  }
  for (const loop of loops) {
    if (placed.has(loop.paneId)) continue;
    if (loop.state === 'paused') groups.stuck.push({ key: 'loop:' + loop.id, loop });
    else if (loop.state === 'running') groups.running.push({ key: 'loop:' + loop.id, loop });
  }
  const since = ({ pane, loop }: NowRow) => (loop ? Date.parse(loop.startedAt) || 0 : pane?.now?.since ?? 0);
  groups.stuck.sort((a, b) => (b.pane?.failedAt ?? since(b)) - (a.pane?.failedAt ?? since(a)));
  groups.running.sort((a, b) => since(b) - since(a));
  groups.ended.sort((a, b) => ended.get(b.pane.id)!.at - ended.get(a.pane.id)!.at);
  return groups;
}

/** What needs the person outside the panes and loops: the bot runs to approve and the results to review. */
export interface NowAsks { approvals: number; results: number }

/** The figure of each state: `check` counts all that 확인 필요 lists, the approvals and the results too (MC-608). */
export function nowCounts(groups: NowGroups, { approvals, results }: NowAsks = { approvals: 0, results: 0 }): Record<NowState, number> {
  return { check: groups.waiting.length + groups.stuck.length + approvals + results, running: groups.running.length, ended: groups.ended.length, rest: groups.rest.length };
}

/** Where a row's work is: its workspace, or an independent bot's own folder. */
export function placeOf({ pane, loop }: NowRow, shell: ShellModel | null): string {
  const id = pane?.workspaceId ?? loop?.workspaceId;
  const workspace = shell?.workspaces.find((candidate) => candidate.id === id);
  if (workspace) return workspace.name;
  const folder = pane && shell?.bots?.find((bot) => bot.id === pane.id)?.folder;
  return folder?.split(/[\\/]/).filter(Boolean).pop() ?? '';
}

/** What drives the row, when it is not the person: a loop, or a bot with work of its own (every pane has a bot's name). */
export function kindOf({ pane, loop }: NowRow, shell: ShellModel | null): 'loop' | 'bot' | null {
  if (loop) return 'loop';
  const bot = pane && shell?.bots?.find((candidate) => candidate.id === pane.id);
  return bot && (bot.instructed || !bot.workspaceId || (bot.jobs ?? 0) > 0) ? 'bot' : null;
}

/** The steps of a row's request, sent only while 작업 현황 shows. */
export function stepsOf({ pane }: NowRow, model: DashboardModel) {
  return (pane && model.steps?.[pane.id]) ?? [];
}

/** What a row under way or stuck does now, and for how long. A pane's steps are counted; a loop says its round instead. */
export function rowWords({ pane, loop }: NowRow, t: Translate, now: number): { line: string; done: number; total: number; time: string } {
  if (loop) return { line: loopRowText(loop, t, now).detail, done: 0, total: 0, time: formatMinutes(drivenMinutes(loop, now), t) };
  const doing = pane?.now;
  return { line: doing?.line ?? pane?.activity ?? '', done: doing?.done ?? 0, total: doing?.total ?? 0, time: doing?.clock ?? '' };
}
