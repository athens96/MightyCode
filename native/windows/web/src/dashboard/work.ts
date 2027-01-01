import { maximumDraft } from '../composer/keys';
import type { ComposerState } from '../composer/types';
import { remoteLoopKey } from '../loops/remote';
import type { LoopRecord, RemoteLoopGroup } from '../loops/types';
import { desktopWork } from '../review/waiting';
import type { PaneInfo } from '../shell/types';
import type { RunSession } from '../store/models';
import type { StoreState } from '../store/store';

export const states = ['running', 'waiting', 'failed', 'done', 'paused', 'stopped', 'offline', 'idle'] as const;
export type Status = typeof states[number];
export interface Job {
  key: string;
  title: string;
  place: string;
  owner: string;
  status: Status;
  remote?: boolean;
  pane?: PaneInfo;
  session?: RunSession;
  loop?: LoopRecord;
  loopKey?: string;
  parent?: Job;
  result?: string;
  at?: number;
}

type Input = Pick<StoreState, 'shell' | 'snapshot' | 'loops' | 'remoteLoops'>;
const date = (value?: string | null) => value ? Date.parse(value) : NaN;
const active = (loop: LoopRecord) => loop.state === 'running' || loop.state === 'paused';

function status(pane: PaneInfo, session: RunSession | undefined, ended: boolean): Status {
  if (pane.now || pane.tone === 'run' || session?.status === 'running') return 'running';
  if (pane.kind === 'shell') return 'idle';
  if (pane.failedAt != null || pane.tone === 'err' || session?.status === 'error') return 'failed';
  if (session?.status === 'stopped' || pane.tone === 'stop') return 'stopped';
  return ended || pane.tone === 'done' || session?.status === 'completed' ? 'done' : 'idle';
}

// A pane has one latest task. Attach its driving loop once. Older loops have independent
// records and can open only their own detail, never a later request in the same pane.
export function jobsOf({ shell, snapshot, loops, remoteLoops }: Input): Job[] {
  const { waiting, offline } = desktopWork(shell);
  const asked = new Set(waiting.map(p => p.id));
  const spaces = new Map(shell?.workspaces.map(w => [w.id, w]));
  const mirrors = new Map(snapshot?.workspaces?.map(w => [w.id, w.remote]));
  const sessions = new Map(snapshot?.sessions.map(s => [s.id, s]));
  const ended = new Map(shell?.dashboard?.ended?.map(e => [e.id, e]));
  const panes = new Map<string, Job>();
  for (const pane of shell?.panes ?? []) {
    if (pane.kind !== 'claude' && pane.kind !== 'shell') continue;
    const space = spaces.get(pane.workspaceId);
    const candidate = sessions.get(pane.id);
    const session = candidate?.workspaceId === pane.workspaceId ? candidate : undefined;
    const end = ended.get(pane.id);
    const state = offline.has(pane.workspaceId) ? 'offline' : asked.has(pane.id) ? 'waiting' : status(pane, session, !!end);
    panes.set(pane.id, {
      key: JSON.stringify([pane.workspaceId, pane.id]), title: pane.title, pane, session,
      remote: !!(space?.mirror || space?.ssh || space?.server || pane.mirror || pane.ssh || mirrors.get(pane.workspaceId)),
      place: [space?.remoteHost, space?.name].filter(Boolean).join(' · '),
      owner: [pane.bot && '@' + pane.bot, pane.agentLabel || pane.provider].filter(Boolean).join(' · '),
      status: state, result: end?.result, at: pane.now?.since ?? end?.at ?? pane.failedAt ?? date(session?.runTiming?.finishedAt),
    });
  }
  const records: { loop: LoopRecord; group?: RemoteLoopGroup }[] = loops.loops
    .filter(loop => loops.enabled || loop.state === 'running').map(loop => ({ loop }));
  for (const group of remoteLoops ?? []) for (const loop of group.loops) records.push({ loop, group });
  records.sort((a, b) => Number(active(b.loop)) - Number(active(a.loop)) || date(b.loop.startedAt) - date(a.loop.startedAt));
  const seen = new Set<string>();
  const history: Job[] = [];
  for (const { loop, group } of records) {
    const loopKey = group ? remoteLoopKey(group.connectionId, loop.id) : loop.id;
    if (loop.state === 'draft' || seen.has(loopKey)) continue;
    seen.add(loopKey);
    const target = group ? loop.remotePaneId : loop.paneId;
    const job = target ? panes.get(target) : undefined;
    const space = job?.pane && spaces.get(job.pane.workspaceId);
    const mirror = job?.pane && mirrors.get(job.pane.workspaceId);
    const matches = group
      ? space?.mirror && space.server === group.connectionId && (!mirror || mirror.workspaceId === loop.workspaceId && mirror.connectionId === group.connectionId)
      : !space?.mirror && !mirror && job?.pane?.workspaceId === loop.workspaceId;
    const disconnected = group && (!group.live || group.error);
    const state = disconnected ? 'offline' : loop.proposals?.items?.some(item => !item.auto && item.status === 'waiting') && active(loop) ? 'waiting'
      : loop.state === 'passed' ? 'done' : loop.state;
    const finish = date(loop.finishedAt);
    const latest = job?.session?.runTiming;
    const current = active(loop) || (job && !['running', 'waiting'].includes(job.status)
      && ((job.status === 'idle' && !latest) || (job.at || date(latest?.startedAt)) <= finish));
    if (job && matches && current && !job.loop) {
      job.loop = loop;
      job.loopKey = loopKey;
      // First that holds: offline; waiting (the pane's own card, or the loop's proposal); running (the pane or the loop); the loop's
      // state. A person can work in the pane while its loop is paused, so a paused loop names only a pane at rest.
      const kept = job.status === 'offline' || (!disconnected && (job.status === 'waiting' || (job.status === 'running' && state !== 'waiting')));
      if (!kept) job.status = state;
      job.at = finish || date(loop.startedAt);
    } else {
      history.push({
        key: JSON.stringify([loopKey]), loopKey, loop, title: loop.title || loop.goal, owner: loop.bot || loop.progress?.agent || '',
        place: group?.hostName ?? spaces.get(loop.workspaceId)?.name ?? '', status: state, at: finish || date(loop.startedAt),
      });
    }
  }
  for (const job of panes.values()) {
    const id = job.session?.parentSessionId || job.session?.compareMember?.parentId;
    const parent = id && panes.get(id);
    if (parent && parent !== job && parent.pane?.workspaceId === job.pane?.workspaceId) job.parent = parent;
  }
  return [...panes.values(), ...history].sort((a, b) => states.indexOf(a.status) - states.indexOf(b.status) || (b.at || 0) - (a.at || 0));
}

// Resolve each chain once, even for a malformed cycle or a deeply nested delegation.
export function families(jobs: Job[]) {
  const roots = new Map<Job, Job>();
  const groups = new Map<Job, Job[]>();
  for (const job of jobs) {
    const path = new Set<Job>();
    let node = job;
    while (node.parent && !roots.has(node) && !path.has(node)) {
      path.add(node);
      node = node.parent;
    }
    const root = roots.get(node) ?? node;
    roots.set(root, root);
    for (const child of path) roots.set(child, root);
    const group = groups.get(root) ?? [root];
    if (job !== root) group.push(job);
    groups.set(root, group);
  }
  return { groups, roots };
}

export function emptyComposer(c: ComposerState | undefined, id: string) {
  return c?.paneId === id && c.kind === 'claude' && c.primary === 'send' && !c.canSend && !c.primaryEnabled && !c.busy && !c.starting && !c.stopping
    && !c.checkingRuntime && !c.checkingModels && !c.blocked && !c.hold && !c.attachmentError
    && c.attachmentsLoading === false && c.attachments?.length === 0 && c.queue?.held.length === 0 && c.queue.items.length === 0;
}

// The graph input can be truncated or contain instructions. The transcript itself
// can include held deliveries. Require both receipt IDs and the actual editor words.
export function retryText(job: Job, state: Pick<StoreState, 'composers' | 'pending' | 'manualSends'>) {
  const s = job.session;
  if (!s || !job.pane || job.status !== 'failed' || job.remote || job.loop || s.ownerSessionId || s.askTarget
    || s.kind !== 'claude' || s.status !== 'error' || s.draft || s.parentSessionId || s.compareMember
    || state.pending[s.id]?.length || !emptyComposer(state.composers[s.id], s.id)) return;
  const sent = state.manualSends?.[s.id];
  const run = s.graphRuns?.at(-1);
  if (!sent?.entryId || !sent.runId || run?.id !== sent.runId || run.noticeRun || run.status !== 'error' || run.source?.kind !== 'desktop') return;
  const entry = s.logs.findLast(item => item.kind === 'user');
  if (entry?.id === sent.entryId && entry.source?.kind === 'desktop' && !entry.images?.length
    && entry.text.length <= maximumDraft && entry.text.trim() === sent.text && sent.text.trim()) return entry.text;
}

export interface Span { id: string; start: number; end: number; wait: boolean; live: boolean; detail?: string; iteration?: number; improvement?: number }

// Elapsed time includes decisions. Draw those separately, without inferring work
// from silence or using a pane's creation date as the beginning of a request.
export function spans(job: Job, permissions: StoreState['permissions'], now: number): Span[] {
  const { pane, session, loop, status } = job;
  const items: Span[] = [];
  function add(id: string, start: number, end: number, live: boolean, wait = false, detail?: string, iteration?: number, improvement?: number) {
    if (live) end = now;
    if (Number.isFinite(start) && Number.isFinite(end) && end > start) items.push({ id, start, end, live, wait, detail, iteration, improvement });
  }
  const timing = session?.runTiming;
  const running = status === 'running' || status === 'waiting';
  const start = timing?.isApproximate ? NaN : pane?.now?.since ?? date(timing?.startedAt);
  const end = timing?.isApproximate ? NaN : date(timing?.finishedAt);
  if (loop) {
    const rounds = [...loop.iterations, ...loop.improvements ?? [], ...loop.limitRuns ?? []];
    rounds.forEach((round, i) => add('round' + i, date(round.startedAt), date(round.finishedAt),
      running && loop.state === 'running' && 'outcome' in round && round.outcome === 'running' && !round.finishedAt,
      false, undefined, 'n' in round ? round.n : undefined, 'round' in round ? round.round : undefined));
    if (!items.length && loop.state === 'running' && running) {
      add('phase', pane?.now && !timing?.isApproximate ? start : date(loop.progress?.since), now, true);
    } else if (!rounds.length && !active(loop)) {
      add('loop', date(loop.startedAt), date(loop.finishedAt), false);
    }
    for (const item of loop.proposals?.items ?? []) {
      if (item.auto) continue;
      add('proposal' + item.id, date(item.at), date(item.decidedAt), status === 'waiting' && item.status === 'waiting', true, item.title);
    }
  } else {
    if (!running || !timing?.finishedAt || pane?.now?.since != null) add('run', start, end, running);
  }
  if (status === 'waiting' && pane) {
    for (const p of permissions[pane.id] ?? []) {
      if (p.id === pane.pendingRequestId && p.state === 'pending') add('permission/' + p.id, date(p.receivedAt), now, true, true, p.summary);
    }
  }
  const run = session?.graphRuns?.at(-1);
  for (const plan of session?.planHistory ?? []) {
    if (run && (plan.graphRunId === run.id || plan.runId === run.id)) add('plan/' + plan.id, date(plan.receivedAt), date(plan.decidedAt), false, true);
  }
  return items;
}
