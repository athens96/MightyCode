import fs from 'node:fs';
import path from 'node:path';
import type { MobileLoop, MobileLoopRounds } from '@/api/types';
import { resetLanguage, t } from '@/lib/i18n';
import {
  buildMobileFinalSummary,
  isNewTestAdded,
  loopReview,
  loopTurns,
  netChangedFiles,
  parseLoop,
  parseLoopRounds,
  parseLoops,
  pauseGuideKey,
  waitingLoopCount,
  rowChip,
  sanitizeDisplayText,
  unreadAgentNotesCount,
  whyProgressNow,
} from '@/lib/loops';

beforeAll(() => resetLanguage('ko'));
afterAll(() => resetLanguage());

function makeLoop(over: Partial<MobileLoop> = {}): MobileLoop {
  return {
    id: 'loop-mob-1',
    paneId: 'p1',
    workspaceId: 'w1',
    title: '모바일 v0.7.0 테스트',
    goal: '루프 진행/이유/결과를 모바일에서도 한눈에 보여준다.',
    state: 'passed',
    phase: 'done',
    bot: 'loopbot',
    paneOpen: true,
    criteria: [
      {
        id: 'c1',
        text: 'Mobile unit tests',
        check: { kind: 'command', name: 'mobile', command: 'npm test', cwd: 'mobile' },
        level: 'L2',
        status: 'passed',
        evidence: { level: 'L2', summary: '20 passed', at: '2026-12-04T01:02:00Z', durationMs: 900 },
      },
    ],
    limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      {
        n: 1,
        kind: 'build',
        runId: 'run-1',
        startedAt: '2026-12-04T01:00:00Z',
        finishedAt: '2026-12-04T01:02:00Z',
        outcome: 'passed',
        failed: [],
        changedFiles: 2,
        added: 30,
        removed: 5,
        costUsd: 0.15,
      },
    ],
    improvements: [
      {
        round: 1,
        lens: 'performance',
        runId: 'run-imp-1',
        startedAt: '2026-12-04T01:03:00Z',
        finishedAt: '2026-12-04T01:04:00Z',
        outcome: 'kept',
        changedFiles: 1,
        added: 8,
        removed: 3,
        costUsd: 0.05,
      },
    ],
    guard: { protectedFiles: 10, touched: [], testsAtStart: 50, testsNow: 55, skipsAdded: 0, flags: [] },
    requireNewTest: true,
    costUsd: 0.2,
    startedAt: '2026-12-04T01:00:00Z',
    finishedAt: '2026-12-04T01:04:00Z',
    stopReason: 'passed',
    pauseReason: null,
    baseCommit: 'abcdef12',
    ...over,
  };
}

describe('mobile v0.7.0 loop completion parity, security & performance', () => {
  it('distinguishes merge-waiting and merged bot loops in rowChip (MC-231 parity)', () => {
    const readyToMerge = makeLoop({ state: 'passed', bot: 'loopbot', mergedCommit: null });
    expect(rowChip(readyToMerge, true, t)).toEqual({ label: t('loop.ui.state.mergeWaiting'), tone: 'wait' });

    const merged = makeLoop({ state: 'passed', bot: 'loopbot', mergedCommit: '7ca7005f' });
    expect(rowChip(merged, false, t)).toEqual({ label: t('loop.ui.state.merged'), tone: 'done' });

    const inPlace = makeLoop({ state: 'passed', bot: null, mergedCommit: null });
    expect(rowChip(inPlace, true, t)).toEqual({ label: t('loop.ui.state.passed'), tone: 'done' });
  });

  it('defensively parses limitRuns (MC-230) and agentNotes from wire payloads', () => {
    const parsed = parseLoop({
      id: 'l-wire',
      paneId: 'p1',
      workspaceId: 'w1',
      title: 'Wire test',
      goal: 'Goal',
      state: 'running',
      phase: 'repair',
      criteria: [],
      limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 3 },
      iterations: [],
      limitRuns: [
        {
          kind: 'build',
          n: 1,
          runId: 'r-limit',
          startedAt: '2026-12-04T01:00:00Z',
          changedFiles: 2,
          added: 12,
          removed: 1,
          costUsd: 0.14,
          inTurn: true,
        },
      ],
      agentNotes: [
        {
          id: 'note-1',
          at: '2026-12-04T01:01:00Z',
          from: '@backend',
          fromPaneId: 'p-back',
          text: 'Endpoint ready',
          delivered: true,
        },
        { bad: 'ignored' },
      ],
      guard: {},
      costUsd: 0.14,
    });

    expect(parsed?.limitRuns).toHaveLength(1);
    expect(parsed?.limitRuns?.[0]).toMatchObject({ runId: 'r-limit', changedFiles: 2, inTurn: true });
    expect(parsed?.agentNotes).toHaveLength(1);
    expect(parsed?.agentNotes?.[0]).toMatchObject({ id: 'note-1', from: '@backend', delivered: true });
  });

  it('builds final report summary, live why-now text, pause guidance, new-test check, and Bidi sanitization', () => {
    const loop = makeLoop();
    expect(isNewTestAdded(loop)).toBe(true);
    expect(isNewTestAdded(makeLoop({ guard: { protectedFiles: 1, touched: [], testsAtStart: 50, testsNow: 50, skipsAdded: 0, flags: [] } }))).toBe(false);

    const { turns } = loopTurns(loop);
    const rounds: MobileLoopRounds = {
      protocol: 1,
      rounds: {
        'run-1': {
          runId: 'run-1',
          asked: 'Build',
          plan: [],
          said: [],
          uses: {},
          helpers: [],
          answer: 'Added mobile final summary card.',
          files: [],
          more: 0,
          checks: [],
          live: false,
        },
        'run-imp-1': {
          runId: 'run-imp-1',
          asked: 'Improve',
          plan: [],
          said: [],
          uses: {},
          helpers: [],
          answer: 'Avoided O(T^2) turn lookup and stopped polling finished loops.',
          files: [],
          more: 0,
          checks: [],
          live: false,
        },
      },
      live: null,
    };

    const summary = buildMobileFinalSummary(loop, turns, rounds);
    expect(summary.criteriaPassed).toBe(1);
    expect(summary.criteriaTotal).toBe(1);
    expect(summary.newTestAdded).toBe(true);
    expect(summary.newTestCount).toBe(5);
    expect(summary.conclusion).toBe('Added mobile final summary card.');
    expect(summary.keptImprovements).toHaveLength(1);
    expect(summary.keptImprovements[0]?.summary).toContain('O(T^2)');

    const running = makeLoop({
      state: 'running',
      progress: { step: 'check', since: '2026-12-04T01:02:00Z' },
    });
    expect(whyProgressNow(running, t)).toBe(t('loop.ui.progress.why.check'));
    expect(pauseGuideKey({ pauseReason: 'checkTimedOut' })).toBe('loop.ui.pause.guide.checkTimedOut');
    // MC-245: the phone has no fallback switch, so a usage-limit pause only says to wait.
    expect(pauseGuideKey({ pauseReason: 'usageLimit' })).toBe('loop.ui.pause.guide.usageLimitWait');
    expect(t('loop.ui.pause.guide.usageLimitWait')).not.toContain('아래');
    // MC-489: a loop paused for the pane's account-switch card says what to do.
    expect(pauseGuideKey({ pauseReason: 'accountSwitch' })).toBe('loop.ui.pause.guide.accountSwitch');
    // MC-604: so does one whose agent was not started for want of the person's yes.
    expect(pauseGuideKey({ pauseReason: 'repoConfig' })).toBe('loop.ui.pause.guide.repoConfig');
    expect(sanitizeDisplayText('clean\u202Ebidi\u0007text')).toBe('cleanbiditext');
  });

  // MC-245 (release review of 0.7.0): what the phone shows has to match the computer.
  it('counts a file changed in two kept turns once, as the desktop report does', () => {
    const iteration = (n: number, outcome: string) => ({
      n, kind: n === 1 ? 'build' : 'repair', runId: `run-${n}`, startedAt: '2026-12-04T01:00:00Z', finishedAt: '2026-12-04T01:02:00Z',
      outcome, failed: [], changedFiles: 1, added: 10, removed: 2, costUsd: 0.1,
    });
    const loop = parseLoop({
      id: 'loop-1', paneId: 'p1', workspaceId: 'w1', title: 't', goal: 'g', state: 'passed', phase: 'done',
      criteria: [], limits: { maxIterations: 10, maxMinutes: 60 },
      iterations: [iteration(1, 'failed'), iteration(2, 'passed')], improvements: [], judgements: [],
      createdAt: '2026-12-04T00:59:00Z', startedAt: '2026-12-04T01:00:00Z', finishedAt: '2026-12-04T01:06:00Z',
    })!;
    const round = (runId: string, files: unknown[], more = 0) => ({
      runId, asked: 'x', plan: [], said: [], uses: {}, helpers: [], answer: 'done', files, more, checks: [], live: false,
    });
    const a = { path: 'src/a.ts', status: 'M', added: 10, removed: 2 };
    const { turns } = loopTurns(loop);

    const same = parseLoopRounds({ protocol: 1, rounds: { 'run-1': round('run-1', [a]), 'run-2': round('run-2', [a]) } });
    expect(netChangedFiles(turns, same)).toEqual({ files: 1, added: 20, removed: 4 });
    expect(buildMobileFinalSummary(loop, turns, same).changedFiles).toBe(1);

    // Added in one turn and deleted in the next is no change; a file past the listed ones still counts.
    const net = parseLoopRounds({
      protocol: 1,
      rounds: {
        'run-1': round('run-1', [{ path: 'tmp.ts', status: 'A', added: 5, removed: 0 }, a]),
        'run-2': round('run-2', [{ path: 'tmp.ts', status: 'D', added: 0, removed: 5 }], 2),
      },
    });
    expect(netChangedFiles(turns, net)).toEqual({ files: 3, added: 10, removed: 2 });

    // Without the rounds' file lists the turns' own counts are added up, as before.
    expect(netChangedFiles(turns, null)).toEqual({ files: 2, added: 20, removed: 4 });
  });

  it('shows no loops, and counts none, for a computer whose loops switch is off', () => {
    const paused = { id: 'l1', paneId: 'p1', workspaceId: 'w1', title: 'Paused', goal: 'g', state: 'paused', phase: 'verify', criteria: [], iterations: [] };
    const off = parseLoops({ protocol: 1, enabled: false, loops: [paused] });
    expect(off.enabled).toBe(false);
    expect(off.loops).toEqual([]);
    expect(waitingLoopCount(off)).toBe(0);
    const on = parseLoops({ protocol: 1, enabled: true, loops: [paused] });
    expect(on.loops).toHaveLength(1);
    expect(waitingLoopCount(on)).toBe(1);
  });

  it('memoizes mobile loop cards and avoids finished-loop polling and O(T^2) index lookups', () => {
    const componentsSource = fs.readFileSync(path.resolve(__dirname, '../components/loops.tsx'), 'utf8');
    const detailSource = fs.readFileSync(path.resolve(__dirname, '../../app/host/[hostId]/loop/[loopId].tsx'), 'utf8');

    expect(componentsSource).toContain('export const LoopRow = memo(');
    expect(componentsSource).toContain('export const LoopRoundCard = memo(');
    expect(detailSource).not.toContain('turns.indexOf(turn)');
    expect(detailSource).toContain('turnIndexByKey');
    expect(detailSource).toContain('!loop || !finished ? <LoopsPoller');
    expect(detailSource).toContain('AppState.addEventListener');
  });

  it('keeps guard-unavailable and usage-limit-run merge parity on mobile', () => {
    // Guard unavailable with stale test delta must not claim a new test was added.
    const unavailableGuard = makeLoop({
      requireNewTest: true,
      guard: { protectedFiles: 10, touched: [], testsAtStart: 50, testsNow: 55, skipsAdded: 0, flags: [], unavailable: true, unavailableReason: 'sshLost' },
    });
    expect(isNewTestAdded(unavailableGuard)).toBe(false);

    // Passed bot loop whose edits happened only in a paused usage-limit run must still show merge-waiting.
    const limitOnlyChanges = makeLoop({
      state: 'passed',
      bot: 'loopbot',
      mergedCommit: null,
      iterations: [],
      improvements: [],
      limitRuns: [
        {
          kind: 'build',
          n: 1,
          lens: null,
          runId: 'r-limit-1',
          startedAt: '2026-12-04T01:00:00Z',
          finishedAt: '2026-12-04T01:01:00Z',
          changedFiles: 2,
          added: 18,
          removed: 3,
          costUsd: 0.14,
          inTurn: false,
        },
      ],
    });
    expect(loopReview(limitOnlyChanges, true)).toBe('open');
    expect(rowChip(limitOnlyChanges, true, t)).toEqual({ label: t('loop.ui.state.mergeWaiting'), tone: 'wait' });
  });

  it('aligns mobile detail header chip with rowChip and counts unread peer agent notes for list badges', () => {
    const active = makeLoop({
      state: 'running',
      agentNotes: [
        { id: 'n1', at: '2026-12-04T01:02:00Z', from: '@backend', text: 'API live', delivered: true },
        { id: 'n2', at: '2026-12-04T01:03:00Z', from: '@qa', text: 'Recheck dark theme', delivered: false },
      ],
    });
    expect(unreadAgentNotesCount(active)).toBe(1);
    expect(unreadAgentNotesCount({ ...active, state: 'passed' })).toBe(0);

    const componentsSource = fs.readFileSync(path.resolve(__dirname, '../components/loops.tsx'), 'utf8');
    const detailSource = fs.readFileSync(path.resolve(__dirname, '../../app/host/[hostId]/loop/[loopId].tsx'), 'utf8');
    expect(componentsSource).toContain('unreadAgentNotesCount(loop)');
    expect(detailSource).toContain('rowChip(loop, Boolean(loop.paneOpen), t)');
  });

  it('preserves mergedBaseBranch on mobile when the bot pane is cleaned up after merge', () => {
    const parsed = parseLoop({
      id: 'loop-merged-dev',
      paneId: 'p-gone',
      workspaceId: 'w1',
      paneOpen: false,
      title: 'Release prep',
      goal: 'Merge to develop',
      state: 'passed',
      phase: 'done',
      bot: 'loopbot',
      mergedCommit: '7ca7005f61a4',
      mergedBaseBranch: 'develop',
      criteria: [],
      limits: { maxIterations: 5, maxMinutes: 30, maxCostUsd: 5 },
      iterations: [],
      guard: { protectedFiles: 1, touched: [], skipsAdded: 0, flags: [] },
      costUsd: 0.2,
      startedAt: '2026-12-04T01:00:00Z',
    });
    expect(parsed).not.toBeNull();
    expect(parsed!.mergedCommit).toBe('7ca7005f61a4');
    expect(parsed!.mergedBaseBranch).toBe('develop');

    const detailSource = fs.readFileSync(path.resolve(__dirname, '../../app/host/[hostId]/loop/[loopId].tsx'), 'utf8');
    expect(detailSource).toContain('loop.mergedBaseBranch');
  });
});
