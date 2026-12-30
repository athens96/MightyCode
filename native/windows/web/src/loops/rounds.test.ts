import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import { LoopRoundCard, turnLabel } from './LoopRoundCard';
import { drivenMinutes, ranLong } from './model';
import { answerLine, loopTurns, planDone, roundOf, roundsKey, turning, whyTurn, type LoopRound } from './rounds';
import type { LoopIteration, LoopRecord } from './types';

const t = (key: string, values?: Record<string, string | number>) => (values ? `${key}${JSON.stringify(values)}` : key);

const iteration = (n: number, at: string, over: Partial<LoopIteration> = {}): LoopIteration => ({
  n, kind: n === 1 ? 'build' : 'repair', runId: `r${n}`, startedAt: at, finishedAt: at, outcome: 'passed', failed: [], changedFiles: 1, added: 1, removed: 0, costUsd: 0.1, ...over,
});

const loop = (over: Partial<LoopRecord> = {}): LoopRecord => ({
  id: 'l', paneId: 'p', workspaceId: 'w', title: 't', goal: 'g', state: 'running', phase: 'build',
  criteria: [{ id: 'c1', text: 'Unit tests', check: { kind: 'command', name: 'test', command: 'npm test' }, level: 'L2', status: 'pending' }],
  limits: { maxIterations: 10, maxMinutes: 360, maxCostUsd: 5 }, iterations: [], costUsd: 0, startedAt: '2026-11-30T00:00:00Z',
  guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] }, ...over,
});

const round = (over: Partial<LoopRound> = {}): LoopRound => ({
  runId: 'r1', asked: 'fix it', plan: [{ text: 'Read', status: 'completed', files: 0 }, { text: 'Write', status: 'in_progress', files: 2 }],
  said: [{ text: 'Reading first.' }], uses: { read: 3, edit: 1 }, helpers: [], answer: '## Done\n\n**Both** fixed.', base: 't0', tree: 't1',
  files: [{ path: 'src/a.ts', status: 'M', added: 2, removed: 1 }], more: 0, checks: [{ id: 'c1', passed: true, summary: '12 passed', durationMs: 900 }], live: false, ...over,
});

const judged = (at: string, verdict: string) => ({ at, verdict, reason: 'because', costUsd: 0 });

describe('MC-151: a loop as its turns', () => {
  it('puts every turn in one line of time, each judgement with the turn it came after', () => {
    const { turns, loose } = loopTurns(loop({
      iterations: [iteration(1, '2026-11-30T01:00:00Z'), iteration(2, '2026-11-30T03:00:00Z')],
      improvements: [{ round: 1, lens: 'ux', startedAt: '2026-11-30T02:00:00Z', outcome: 'kept', changedFiles: 0, added: 0, removed: 0, costUsd: 0 }],
      judgements: [judged('2026-11-30T00:30:00Z', 'met'), judged('2026-11-30T01:30:00Z', 'notMet'), judged('2026-11-30T02:30:00Z', 'notMet'), judged('2026-11-30T02:40:00Z', 'met')],
    }));
    expect(turns.map((turn) => turn.key)).toEqual(['i1', 'm1-ux', 'i2']);
    expect(turns.map((turn) => turn.judgements.map((j) => j.verdict))).toEqual([['notMet'], ['met', 'notMet'], []]);
    expect(loose).toHaveLength(1);
  });

  it('says why a turn was asked for', () => {
    const failed = loop({ iterations: [iteration(1, '2026-11-30T01:00:00Z', { outcome: 'failed', failed: ['c1'] }), iteration(2, '2026-11-30T02:00:00Z')] });
    const of = (record: LoopRecord, index: number) => whyTurn(record, loopTurns(record).turns, index, t as never);
    expect(of(failed, 0)).toBe('loop.ui.round.why.goal');
    expect(of(failed, 1)).toContain('Unit tests');
    const rejected = loop({ iterations: failed.iterations.map((it) => ({ ...it, outcome: 'passed' as const, failed: [] })), judgements: [judged('2026-11-30T01:30:00Z', 'notMet')] });
    expect(of(rejected, 1)).toBe('loop.ui.round.why.judge');
    expect(of(loop({ iterations: rejected.iterations }), 1)).toBe('loop.ui.round.why.repair');
    // The guard's newest words are the newest turn's while it runs, never an older one's.
    const guarded = loop({ iterations: [...rejected.iterations, iteration(3, '2026-11-30T03:00:00Z', { outcome: 'running' })], guard: { ...loop().guard, flags: ['testsRemoved'] } });
    expect(of(guarded, 1)).toBe('loop.ui.round.why.repair');
    expect(of(guarded, 2)).toContain('loop.ui.round.why.guard');
  });

  it('finds the round of a turn, the one under way only for the turn that runs', () => {
    const { turns } = loopTurns(loop({ iterations: [iteration(1, '2026-11-30T01:00:00Z'), iteration(2, '2026-11-30T02:00:00Z', { runId: null, outcome: 'running', finishedAt: null })] }));
    const answer = { rounds: { r1: round() }, live: round({ runId: 'r2', live: true }) };
    expect(roundOf(answer, turns[0]!)?.runId).toBe('r1');
    expect(roundOf(answer, turns[1]!)?.live).toBe(true);
    expect(roundOf({ rounds: {}, live: answer.live }, turns[0]!)).toBeNull();
    expect(roundOf(null, turns[0]!)).toBeNull();
    expect(planDone(round())).toEqual({ done: 1, all: 2 });
  });

  it('reads the line of an answer that says something, and when to read again', () => {
    expect(answerLine('---\n## **Done**: `a` works\nmore')).toBe('Done: a works');
    expect(answerLine('\n\n')).toBe('');
    expect(answerLine('x'.repeat(400))).toHaveLength(160);
    const running = loop({ iterations: [iteration(1, '2026-11-30T01:00:00Z', { outcome: 'running' })], progress: { step: 'build', since: 's' } });
    expect(turning(running)).toBe(true);
    expect(turning({ ...running, progress: { step: 'check', since: 's' } })).toBe(false);
    expect(roundsKey(running)).not.toBe(roundsKey({ ...running, iterations: [iteration(1, '2026-11-30T01:00:00Z')] }));
  });

  it('draws a turn opened as its reason, plan, work, result, changes and judgement, and folded as one line', () => {
    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t } as unknown as AppServices;
    const record = loop({ iterations: [iteration(1, '2026-11-30T01:00:00Z')], judgements: [judged('2026-11-30T01:30:00Z', 'notMet')] });
    const turn = loopTurns(record).turns[0]!;
    const draw = (open: boolean, given: LoopRound | null = round()) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services },
      createElement(LoopRoundCard, { loop: record, turn, why: 'the goal', round: given, open, now: 0, onToggle: () => {}, onReveal: () => {} })));
    const html = draw(true);
    for (const name of ['why', 'plan', 'work', 'result', 'changes', 'judged']) expect(html, name).toContain(`data-testid="loop-round-${name}"`);
    for (const words of ['the goal', 'Read', 'Reading first.', '12 passed', 'src/a.ts', 'because', 'loop.ui.round.judgedLacking']) expect(html, words).toContain(words);
    expect(html).toContain('aria-expanded="true"');
    // The judge refused it: the host writes it failed, with no check that failed.
    expect(turnLabel({ ...turn, it: iteration(1, '2026-11-30T01:00:00Z', { outcome: 'failed' }) } as typeof turn, record, t as never).chip.label).toBe('loop.ui.round.judgedLacking');
    expect(turnLabel({ ...turn, it: iteration(1, '2026-11-30T01:00:00Z', { outcome: 'failed', failed: ['c1'] }) } as typeof turn, record, t as never).chip.label).not.toBe('loop.ui.round.judgedLacking');
    const folded = draw(false);
    expect(folded).not.toContain('loop-round-body"');
    expect(folded).toContain('Done');
    expect(folded).toContain('data-testid="loop-round-lacking"');
    expect(draw(true, null)).toContain('loop.ui.round.none');
    // Without the snapshots a file is named and its diff is not offered.
    expect(draw(true, round({ base: undefined }))).toContain('data-testid="loop-round-file" disabled=""');
  });
});

describe('MC-150: a loop that ran long', () => {
  it('is said while it goes on, never once it ended', () => {
    const at = Date.parse('2026-11-30T09:00:00Z');
    const long = loop({ activeMinutes: 359, activeAt: '2026-11-30T08:58:00Z' });
    expect(drivenMinutes(long, at)).toBe(361);
    expect(ranLong(long, at)).toBe(true);
    expect(ranLong({ ...long, state: 'paused' }, at)).toBe(false);
    expect(ranLong({ ...long, state: 'paused', activeMinutes: 400 }, at)).toBe(true);
    expect(ranLong({ ...long, state: 'passed', activeMinutes: 400 }, at)).toBe(false);
  });
});
