import fs from 'node:fs';
import path from 'node:path';
import { getRoutes } from 'expo-router/build/getRoutes';
import type { RouteNode } from 'expo-router/build/Route';
import { createClient, type RelayChannel } from '@/api/client';
import { CAPABILITIES, type MobileLoop, type MobileLoops } from '@/api/types';
import { hasCapability, parseCapabilities } from '@/lib/capabilities';
import { resetLanguage, t } from '@/lib/i18n';
import {
  activeLoopCount,
  answerLine,
  drivenMinutes,
  groupLoops,
  loopRowDetail,
  loopTurns,
  parseLoopRounds,
  parseLoops,
  ranLong,
  roundOf,
  roundsKey,
  stateChip,
  waitingLoopCount,
  whyTurn,
} from '@/lib/loops';
import {
  applyLoopRecord,
  applyLoops,
  forgetLoopsHost,
  markLoops,
  type LoopsByHost,
} from '@/store/loops';

beforeAll(() => resetLanguage('ko'));
afterAll(() => resetLanguage());

function makeLoop(overrides: Partial<MobileLoop> = {}): MobileLoop {
  return {
    id: 'loop-1',
    paneId: 'pane-1',
    workspaceId: 'ws-1',
    title: '테스트 고치기',
    goal: '모든 테스트가 통과하게 만든다',
    state: 'running',
    phase: 'build',
    criteria: [
      {
        id: 'c1',
        text: '유닛 테스트 통과',
        check: { kind: 'command', command: 'npm test', cwd: 'mobile' },
        level: 'L2',
        status: 'pending',
        evidence: null,
      },
    ],
    limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [],
    guard: {
      protectedFiles: 3,
      touched: [],
      testsAtStart: 10,
      testsNow: 10,
      skipsAdded: 0,
      flags: [],
    },
    costUsd: 0.42,
    startedAt: '2026-12-01T00:00:00Z',
    activeMinutes: 15,
    activeAt: '2026-12-01T00:15:00Z',
    ...overrides,
  };
}

function makePayload(overrides: Partial<MobileLoops> = {}): MobileLoops {
  return { protocol: 1, enabled: true, loops: [], ...overrides };
}

describe('MC-158: loops capability and client routes', () => {
  it('recognizes the loops capability only when the host advertises it', () => {
    expect(CAPABILITIES).toContain('loops');
    const withLoops = parseCapabilities({ capabilities: ['bots', 'loops'] });
    const withoutLoops = parseCapabilities({ capabilities: ['bots'] });
    expect(hasCapability(withLoops, 'loops')).toBe(true);
    expect(hasCapability(withoutLoops, 'loops')).toBe(false);
  });

  it('calls GET /m1/loops, GET /m1/loops/{id}/rounds, and POST /m1/loops/{id}/{verb}', async () => {
    const calls: { method: string; path: string; body?: unknown }[] = [];
    const channel: RelayChannel = {
      request: (method, reqPath, body) => {
        calls.push({ method, path: reqPath, body });
        return Promise.resolve({ status: 200, body: { protocol: 1, enabled: true, loops: [] } });
      },
      onNotify: () => () => undefined,
    };
    const client = createClient(channel);
    await client.loops();
    await client.loopRounds('loop/1');
    await client.loopAction('loop/1', 'pause');
    await client.loopAction('loop-2', 'resume');
    await client.loopAction('loop-2', 'stop');
    expect(calls).toEqual([
      { method: 'GET', path: '/m1/loops', body: undefined },
      { method: 'GET', path: '/m1/loops/loop%2F1/rounds', body: undefined },
      { method: 'POST', path: '/m1/loops/loop%2F1/pause', body: {} },
      { method: 'POST', path: '/m1/loops/loop-2/resume', body: {} },
      { method: 'POST', path: '/m1/loops/loop-2/stop', body: {} },
    ]);
  });
});

describe('MC-158: loops rules, time warnings, and turns', () => {
  it('groups loops into waiting, running, finished and counts active/waiting loops', () => {
    const loops = [
      makeLoop({ id: 'done', state: 'passed' }),
      makeLoop({ id: 'run', state: 'running' }),
      makeLoop({ id: 'wait', state: 'paused' }),
      makeLoop({ id: 'draft', state: 'draft' }),
    ];
    const groups = groupLoops(loops);
    expect(groups.map((g) => g.group)).toEqual(['waiting', 'running', 'finished']);
    expect(groups[0]!.loops.map((l) => l.id)).toEqual(['wait']);
    expect(groups[1]!.loops.map((l) => l.id)).toEqual(['run']);
    expect(groups[2]!.loops.map((l) => l.id)).toEqual(['done']);

    const data = makePayload({ loops });
    expect(waitingLoopCount(data)).toBe(1);
    expect(activeLoopCount(data)).toBe(2);
    expect(waitingLoopCount(undefined)).toBe(0);
  });

  it('tracks driven minutes without paused time and triggers ranLong past maxMinutes', () => {
    const now = Date.parse('2026-12-01T01:05:00Z');
    const runningLong = makeLoop({
      state: 'running',
      activeMinutes: 40,
      activeAt: '2026-12-01T00:40:00Z', // +25m -> 65m >= 60m
      limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    });
    expect(drivenMinutes(runningLong, now)).toBe(65);
    expect(ranLong(runningLong, now)).toBe(true);

    const pausedLong = makeLoop({
      state: 'paused',
      activeMinutes: 62,
      activeAt: '2026-12-01T00:10:00Z',
      limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    });
    expect(drivenMinutes(pausedLong, now)).toBe(62);
    expect(ranLong(pausedLong, now)).toBe(true);

    const finishedLong = makeLoop({
      state: 'passed',
      activeMinutes: 120,
      limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    });
    expect(ranLong(finishedLong, now)).toBe(false);
  });

  it('produces state chips, row detail lines, turns, and why explanations', () => {
    expect(stateChip(makeLoop({ state: 'running', pausing: true }), t).tone).toBe('wait');
    expect(stateChip(makeLoop({ state: 'passed' }), t).tone).toBe('done');
    expect(stateChip(makeLoop({ state: 'failed' }), t).tone).toBe('err');

    const withProgress = makeLoop({
      state: 'running',
      progress: {
        step: 'check',
        since: '2026-12-01T00:15:00Z',
        checks: [{ id: 'c1', state: 'running', startedAt: '2026-12-01T00:15:00Z' }],
      },
    });
    const detail = loopRowDetail(withProgress, t, Date.parse('2026-12-01T00:16:30Z'));
    expect(detail.detail).toContain('유닛 테스트 통과');

    const withTurns = makeLoop({
      iterations: [
        {
          n: 1,
          kind: 'build',
          runId: 'run-1',
          startedAt: '2026-12-01T00:00:00Z',
          finishedAt: '2026-12-01T00:05:00Z',
          outcome: 'failed',
          failed: ['c1'],
          changedFiles: 2,
          added: 12,
          removed: 3,
          costUsd: 0.2,
        },
        {
          n: 2,
          kind: 'repair',
          runId: 'run-2',
          startedAt: '2026-12-01T00:06:00Z',
          finishedAt: '2026-12-01T00:10:00Z',
          outcome: 'passed',
          failed: [],
          changedFiles: 1,
          added: 4,
          removed: 1,
          costUsd: 0.15,
        },
      ],
      judgements: [
        {
          at: '2026-12-01T00:11:00Z',
          verdict: 'met',
          reason: 'All requirements satisfied.',
          agent: 'codex',
          costUsd: 0.05,
        },
      ],
    });
    const { turns, loose } = loopTurns(withTurns);
    expect(loose).toHaveLength(0);
    expect(turns).toHaveLength(2);
    expect(turns[1]!.judgements).toHaveLength(1);
    expect(whyTurn(withTurns, turns, 0, t)).toBe(t('loop.ui.round.why.goal'));
    expect(whyTurn(withTurns, turns, 1, t)).toContain('유닛 테스트 통과');
    expect(roundsKey(withTurns)).toContain('run-2:passed:1');
    expect(answerLine('## Fixed\nDetails here')).toBe('Fixed');
  });

  it('parses /m1/loops and /m1/loops/{id}/rounds defensively', () => {
    const parsed = parseLoops({
      protocol: 1,
      enabled: true,
      loops: [
        {
          id: 'l1',
          paneId: 'p1',
          workspaceId: 'w1',
          workspace: 'App',
          branch: 'mighty/p1',
          paneOpen: true,
          title: 'Fix',
          goal: 'Fix all',
          state: 'running',
          phase: 'verify',
          criteria: [{ id: 'c1', text: 'Tests', check: { kind: 'command', command: 'npm test' }, level: 'L2', status: 'passed' }],
          limits: { maxIterations: 5, maxMinutes: 30, maxCostUsd: 3 },
          iterations: [{ n: 1, kind: 'build', runId: 'r1', startedAt: '2026-12-01T00:00:00Z', outcome: 'passed', failed: [], changedFiles: 1, added: 5, removed: 2, costUsd: 0.1 }],
          guard: { protectedFiles: 1, touched: [], testsAtStart: 5, testsNow: 6, skipsAdded: 0, flags: [] },
          costUsd: 0.1,
          progress: { step: 'check', since: '2026-12-01T00:01:00Z', checks: [{ id: 'c1', state: 'passed', durationMs: 1200 }] },
        },
        { title: 'missing id' },
        'junk',
      ],
    });
    expect(parsed.enabled).toBe(true);
    expect(parsed.loops).toHaveLength(1);
    expect(parsed.loops[0]).toMatchObject({ id: 'l1', workspace: 'App', branch: 'mighty/p1', paneOpen: true });
    expect(parsed.loops[0]!.progress?.checks?.[0]).toMatchObject({ id: 'c1', state: 'passed', durationMs: 1200 });
    expect(parseLoops(null)).toEqual({ protocol: 1, enabled: false, loops: [] });

    const rounds = parseLoopRounds({
      protocol: 1,
      rounds: {
        r1: {
          runId: 'r1',
          asked: 'Fix it',
          plan: [{ text: 'Edit code', status: 'completed', files: 1 }],
          said: [{ at: '2026-12-01T00:01:00Z', text: 'Working' }],
          uses: { edit: 2, read: 0 },
          helpers: [{ title: 'Sub', status: 'completed' }],
          answer: 'Fixed the bug.',
          files: [{ path: 'src/a.ts', status: 'M', added: 5, removed: 2 }],
          more: 0,
          checks: [{ id: 'c1', passed: true, summary: 'ok', durationMs: 400 }],
          live: false,
        },
      },
    });
    expect(rounds.rounds.r1?.uses).toEqual({ edit: 2 });
    const turn = loopTurns(parsed.loops[0]!).turns[0]!;
    expect(roundOf(rounds, turn)?.answer).toBe('Fixed the bug.');
  });
});

describe('MC-158: loops store and detail route', () => {
  it('applies newer revisions, drops stale ones, updates a single loop record, and forgets hosts', () => {
    let state: LoopsByHost = {};
    const l1 = makeLoop({ id: 'l1', state: 'running' });
    state = applyLoops(state, 'h1', makePayload({ loops: [l1] }), 2);
    expect(state.h1?.revision).toBe(2);
    expect(applyLoops(state, 'h1', makePayload(), 1)).toBe(state);

    state = applyLoopRecord(state, 'h1', makeLoop({ id: 'l1', state: 'paused' }));
    expect(state.h1?.data?.loops[0]?.state).toBe('paused');

    state = markLoops(state, 'h1', { loading: true, error: 'offline' });
    expect(state.h1).toMatchObject({ loading: true, error: 'offline' });
    state = markLoops(state, 'h1', { loading: false, error: undefined, unsupported: true });
    expect(state.h1?.error).toBeUndefined();
    expect(state.h1?.unsupported).toBe(true);

    expect(forgetLoopsHost(state, 'h1')).toEqual({});
  });

  it('registers the loop detail route above the tabs', () => {
    const appDir = path.join(__dirname, '..', '..', 'app');
    const files: string[] = [];
    const walk = (dir: string, prefix = '.') => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const rel = `${prefix}/${entry.name}`;
        if (entry.isDirectory()) walk(path.join(dir, entry.name), rel);
        else if (/\.tsx?$/.test(entry.name)) files.push(rel);
      }
    };
    walk(appDir);
    const load = Object.assign(() => ({ default: () => null }), {
      keys: () => files,
      resolve: (k: string) => k,
      id: 'app',
    });
    const root = getRoutes(load as never, {
      internal_stripLoadRoute: true,
      platform: 'ios',
      skipGenerated: true,
    } as never) as RouteNode;
    const topRoutes = root.children.map((child) => child.route);
    expect(topRoutes).toContain('host/[hostId]/loop/[loopId]');
  });
});
