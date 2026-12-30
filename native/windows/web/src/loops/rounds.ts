// MC-151: the turns of a loop as one line of time, each with what it was asked for, planned, did, answered and changed (no browser).
import { failedCriterionLabel, guardFlagWords, improvementKey } from './model';
import type { LoopImprovement, LoopIteration, LoopJudgement, LoopRecord } from './types';

type Translate = (key: string, values?: Record<string, string | number>) => string;

/** `loopRounds`'s round (src-tauri loop_rounds.rs). */
export interface LoopRound {
  runId: string;
  asked: string;
  plan: { text: string; status: string; startedAt?: string; endedAt?: string; files: number }[];
  said: { at?: string; text: string }[];
  uses: Record<string, number>;
  helpers: { title: string; status: string }[];
  answer: string;
  base?: string;
  tree?: string;
  files: { path: string; oldPath?: string; status: string; added?: number; removed?: number }[];
  more: number;
  checks: { id: string; passed?: boolean; summary: string; durationMs: number }[];
  live: boolean;
}

export interface LoopRoundsAnswer {
  rounds: Record<string, LoopRound>;
  live?: LoopRound | null;
}

export type LoopTurn = {
  key: string;
  startedAt: string;
  runId: string | null;
  running: boolean;
  /** What was said of it by a judge, newest first. */
  judgements: LoopJudgement[];
} & ({ kind: 'iteration'; it: LoopIteration } | { kind: 'improvement'; it: LoopImprovement });

/** A loop's turns, oldest first, each judgement with the turn it came after; `loose` came before any turn. */
export function loopTurns(loop: Pick<LoopRecord, 'iterations' | 'improvements' | 'judgements'>): { turns: LoopTurn[]; loose: LoopJudgement[] } {
  const turns: LoopTurn[] = [
    ...loop.iterations.map((it): LoopTurn => ({
      kind: 'iteration', it, key: `i${it.n}`, startedAt: it.startedAt ?? '', runId: it.runId ?? null, running: it.outcome === 'running', judgements: [],
    })),
    ...(loop.improvements ?? []).map((it): LoopTurn => ({
      kind: 'improvement', it, key: improvementKey(it), startedAt: it.startedAt, runId: it.runId ?? null, running: it.outcome === 'running', judgements: [],
    })),
  ];
  // A turn without a time keeps its place (an old record's); the sort is stable.
  turns.sort((a, b) => (a.startedAt && b.startedAt ? Date.parse(a.startedAt) - Date.parse(b.startedAt) || 0 : 0));
  const loose: LoopJudgement[] = [];
  for (const judgement of loop.judgements ?? []) {
    const at = Date.parse(judgement.at);
    const after = Number.isNaN(at) ? turns : turns.filter((turn) => !turn.startedAt || Date.parse(turn.startedAt) <= at);
    const turn = after[after.length - 1];
    if (turn) turn.judgements.unshift(judgement);
    else loose.unshift(judgement);
  }
  return { turns, loose };
}

/** Why the turn at `index` was asked for, in words: the goal, the checks that had failed, the guard, or what the judge found lacking. */
export function whyTurn(loop: LoopRecord, turns: readonly LoopTurn[], index: number, t: Translate): string {
  const turn = turns[index];
  if (!turn) return '';
  if (turn.kind === 'improvement') return t(turn.it.proposal ? 'loop.ui.round.why.proposal' : 'loop.ui.round.why.improve');
  if (turn.it.kind === 'build') return t('loop.ui.round.why.goal');
  const before = turns.slice(0, index).reverse();
  const last = before.find((b) => b.kind === 'iteration');
  if (last?.kind === 'iteration' && last.it.failed.length > 0) {
    return t('loop.ui.round.why.failed', { names: last.it.failed.map((id) => failedCriterionLabel(id, loop.criteria)).join(', ') });
  }
  if (before[0]?.judgements[0]?.verdict === 'notMet') return t('loop.ui.round.why.judge');
  // The guard's words are the loop's newest ones: said only of the newest turn, as an older one was asked for by what it said then.
  const flag = index === turns.length - 1 && turn.running ? loop.guard?.flags?.[0] : undefined;
  return flag ? t('loop.ui.round.why.guard', { flag: guardFlagWords(flag, t) }) : t('loop.ui.round.why.repair');
}

/** The first line of an answer that says something, without its Markdown marks. */
export function answerLine(answer: string): string {
  for (const raw of answer.split('\n')) {
    const line = raw.replace(/^[\s>#*\-+|]+/, '').replace(/[*_`]+/g, '').trim();
    if (/[\p{L}\p{N}]/u.test(line)) return line.length > 160 ? line.slice(0, 159) + '…' : line;
  }
  return '';
}

/** How far a plan is: done of all. */
export function planDone(round: LoopRound | null | undefined): { done: number; all: number } {
  const plan = round?.plan ?? [];
  return { done: plan.filter((step) => step.status === 'completed').length, all: plan.length };
}

/** The round of `turn`: the kept one of its run, else the one under way. */
export function roundOf(answer: LoopRoundsAnswer | null, turn: LoopTurn): LoopRound | null {
  if (turn.runId && answer?.rounds[turn.runId]) return answer.rounds[turn.runId]!;
  return turn.running && !turn.runId ? answer?.live ?? null : null;
}

/** What makes the rounds worth reading again: a turn that began, ended or was given its run, and the step the loop is at. */
export function roundsKey(loop: LoopRecord): string {
  const turns = [...loop.iterations, ...(loop.improvements ?? [])].map((it) => `${it.runId ?? ''}:${it.outcome}:${it.changedFiles}`);
  return [loop.id, loop.state, loop.progress?.step ?? '', loop.progress?.since ?? '', ...turns].join('|');
}

/** Whether an agent's turn is under way (its round changes while it works). */
export function turning(loop: Pick<LoopRecord, 'state' | 'progress'>): boolean {
  return loop.state === 'running' && ['build', 'repair', 'improve'].includes(loop.progress?.step ?? '');
}
