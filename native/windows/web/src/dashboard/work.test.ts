import type { ComposerState } from '../composer/types';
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

  it('shows a pane under way as running while its loop is paused, and puts a waiting answer before both', () => {
    const paused = { ...loop, state: 'paused' } as LoopRecord;
    const asks = { ...paused, proposals: { items: [{ id: 'q', status: 'waiting', at: start }] } } as LoopRecord;
    const of = (pane: Partial<PaneInfo>, record: LoopRecord, state: Partial<ShellModel> = {}) => {
      const jobs = jobsOf({ shell: { ...shell, ...state, panes: [{ ...shell.panes[0]!, ...pane }] }, snapshot: null, loops: { enabled: true, loops: [record] } });
      expect(jobs).toHaveLength(1);
      expect(jobs[0]!.loopKey).toBe('L');
      return jobs[0]!.status;
    };
    const run: Partial<PaneInfo> = { tone: 'run', now: { done: 0, total: 0 } };
    expect(of(run, paused)).toBe('running');
    expect(of({}, paused)).toBe('paused');
    expect(of({ tone: 'done' }, paused)).toBe('paused');
    expect(of({}, loop)).toBe('running');
    expect(of(run, asks)).toBe('waiting');
    expect(of({}, asks)).toBe('waiting');
    expect(of({ ...run, pendingPermissions: 1 }, paused)).toBe('waiting');
    expect(of({ ...run, pendingPermissions: 1 }, loop)).toBe('waiting');
  });

  it('keeps a mirror whose computer went away offline, whatever its last rows said', () => {
    const jobs = (live: boolean) => jobsOf({ shell: { ...shell, panes: [{ ...shell.panes[1]!, tone: 'run' }] }, snapshot: null,
      loops: { enabled: true, loops: [] }, remoteLoops: [{ ...remote(live), loops: [{ ...loop, state: 'paused', remotePaneId: 'mirror' }] }] });
    expect(jobs(true).map(job => job.status)).toEqual(['running']);
    expect(jobs(false).map(job => job.status)).toEqual(['offline']);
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

it('requires matching editor words, user entry and run IDs, ignoring injected or clipped graph inputs', () => {
  const source = { kind: 'desktop' };
  const text = 'a'.repeat(20000) + ' keep everything';
  const run = { id: 'r', status: 'error', input: text.slice(0, 16384), source };
  const entry = { id: 'e', kind: 'user', text, source };
  const session = { id: 'p', kind: 'claude', status: 'error', graphRuns: [run], logs: [entry] } as RunSession;
  const job: Job = { ...base, pane: { id: 'p' } as PaneInfo, status: 'failed', session };
  const composer = { paneId: 'p', kind: 'claude', primary: 'send', attachmentsLoading: false, attachments: [],
    queue: { items: [], held: [] } } as unknown as ComposerState;
  const sent = { clientId: 'c', text, entryId: 'e', runId: 'r' };
  const state = { composers: { p: composer }, pending: {}, manualSends: { p: sent } };
  expect(retryText(job, state)).toBe(text);
  run.input = 'skill instructions';
  expect(retryText(job, state)).toBe(text);
  for (const changes of [{ entryId: 'old' }, { runId: 'old' }, { text: 'different' }]) {
    expect(retryText(job, { ...state, manualSends: { p: { ...sent, ...changes } } })).toBeUndefined();
  }
  for (const change of [{ remote: true }, { loop }, { session: { ...session, draft: 'editing' } },
    { session: { ...session, parentSessionId: 'other' } }, { session: { ...session, graphRuns: [{ ...session.graphRuns![0]!, noticeRun: true }] } }]) {
    expect(retryText({ ...job, ...change }, state)).toBeUndefined();
  }
  entry.text = 'held delivery\n\n' + text;
  expect(retryText(job, state)).toBeUndefined();
});

it('skips automatic proposals, zero intervals and unrecorded round times', () => {
  const record = { ...loop, iterations: [{ n: 2, startedAt: start, finishedAt: finish }, { n: 3, finishedAt: finish }],
    proposals: { items: [
      { id: 'auto', auto: true, at: start, decidedAt: finish },
      { id: 'instant', at: start, decidedAt: start },
    ] } } as LoopRecord;
  expect(spans({ ...base, loop: record }, {}, Date.now())).toMatchObject([{ iteration: 2, wait: false }]);
});
