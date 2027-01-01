import { describe, expect, it } from 'vitest';
import type { LoopRecord, RemoteLoopGroup } from '../loops/types';
import type { PaneInfo, ShellModel } from '../shell/types';
import type { RunSession } from '../store/models';
import { families, jobsOf, retryText, spans, type Job } from './work';

const start = '2026-11-01T00:00:00Z';
const finish = '2026-11-05T00:00:00Z';
const loop = { id: 'L', paneId: 'p', workspaceId: 'w', title: 'Loop', iterations: [], state: 'running', startedAt: start } as unknown as LoopRecord;
const remote = (live: boolean): RemoteLoopGroup => ({
  connectionId: 'connection', hostName: 'Other', enabled: true, live, loops: [{ ...loop, remotePaneId: 'mirror' }],
});
const shell = {
  workspaces: [{ id: 'w', local: true }, { id: 'm', server: 'connection', mirror: true }],
  servers: [{ id: 'connection', connected: true }],
  panes: [{ id: 'p', workspaceId: 'w', kind: 'claude' }, { id: 'mirror', workspaceId: 'm', kind: 'claude' }],
} as unknown as ShellModel;
const base: Job = { key: 'p', title: 'Task', status: 'done', place: 'Here', owner: 'Agent' };

describe('work relationships', () => {
  it('distinguishes identical remote and local ids and never links across connections', () => {
    const jobs = (group: RemoteLoopGroup) => jobsOf({ shell, loops: { enabled: true, loops: [loop, loop] }, snapshot: null, remoteLoops: [group] });
    expect(jobs(remote(true)).map(job => job.loopKey)).toEqual(['L', 'remote:connection:L']);
    expect(jobs(remote(false)).find(job => job.remote)?.status).toBe('offline');
    const other = jobs({ ...remote(true), connectionId: 'different' });
    expect(other.find(job => job.loopKey === 'remote:different:L')?.pane).toBeUndefined();
    expect(other.find(job => job.remote)?.loop).toBeUndefined();
  });

  it('does not open a reused pane for an earlier loop or a loop in a different workspace', () => {
    const jobs = jobsOf({
      shell: { ...shell, panes: [{ ...shell.panes[0]!, tone: 'run' }] }, snapshot: null,
      loops: { enabled: true, loops: [{ ...loop, state: 'passed', finishedAt: finish }, { ...loop, id: 'other', workspaceId: 'other' }] },
    });
    expect(jobs.filter(job => job.loop && job.pane)).toHaveLength(0);
    expect(jobs).toHaveLength(3);
  });

  it('resolves a deep chain and a cycle without recursion', () => {
    const jobs = Array.from({ length: 10000 }, (_, i): Job => ({ ...base, key: String(i) }));
    jobs.forEach((job, i) => { job.parent = jobs[i + 1]; });
    expect(families(jobs).groups.get(jobs.at(-1)!)).toHaveLength(jobs.length);
    jobs.at(-1)!.parent = jobs[0];
    expect(families(jobs).groups.size).toBe(1);
  });
});

describe('recorded intervals', () => {
  const timing = { startedAt: start, finishedAt: finish, isApproximate: false, lastObservedAt: finish };
  const session = { runTiming: timing, graphRuns: [{ id: 'r' }], planHistory: [
    { id: 'plan', graphRunId: 'r', receivedAt: start, decidedAt: finish },
    { id: 'stale', graphRunId: 'past', receivedAt: start, decidedAt: finish },
  ] } as RunSession;
  it('uses only the current request and its recorded decisions, even over multiple days', () => {
    const rows = spans({ ...base, session }, {}, Date.now());
    expect(rows.map(r => r.wait)).toEqual([false, true]);
    expect(rows[0]!.end - rows[0]!.start).toBe(4 * 86400000);
  });
  it('does not extrapolate missing, reversed, approximate or offline times', () => {
    for (const runTiming of [{ ...timing, isApproximate: true }, { ...timing, startedAt: 'invalid' },
      { ...timing, finishedAt: undefined }, { ...timing, startedAt: '2027-01-01T00:00:00Z' }]) {
      expect(spans({ ...base, status: 'offline', session: { ...session, runTiming, planHistory: [] } }, {}, Date.now())).toEqual([]);
    }
    expect(spans({ ...base, loop: { ...loop, state: 'paused' } }, {}, Date.now())).toEqual([]);
  });
  it('leaves gaps between iterations and shows a pending proposal from its own timestamp', () => {
    const record = { ...loop, iterations: [{ startedAt: start, finishedAt: finish, outcome: 'failed' }],
      proposals: { items: [{ id: 'p', status: 'waiting', at: finish }] } } as LoopRecord;
    const rows = spans({ ...base, loop: record, status: 'waiting' }, {}, Date.parse(finish) + 1000);
    expect(rows.map(r => [r.wait, r.live])).toEqual([[false, false], [true, true]]);
    expect(rows[1]!.end - rows[1]!.start).toBe(1000);
  });
});

it('does not prepare a retry for a draft, remote, notice or delegated run', () => {
  const run = { status: 'error', input: 'prompt' };
  const session = { kind: 'claude', status: 'error', graphRuns: [run] } as RunSession;
  const job: Job = { ...base, pane: {} as PaneInfo, status: 'failed', session };
  for (const change of [{ remote: true }, { loop }, { session: { ...session, draft: 'editing' } },
    { session: { ...session, parentSessionId: 'other' } }, { session: { ...session, graphRuns: [{ ...session.graphRuns![0]!, noticeRun: true }] } }]) {
    expect(retryText({ ...job, ...change })).toBeUndefined();
  }
});
