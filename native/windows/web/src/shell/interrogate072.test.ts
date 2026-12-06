import { describe, expect, it } from 'vitest';
import type { LoopListAnswer, LoopRecord } from '../loops/types';
import { emptyState, reduce } from '../store/store';
import { startLoopResync } from './loopSync';

const loop = (id: string, state: string): LoopRecord => ({ id, state } as unknown as LoopRecord);

describe('MC-239: a delta that crosses the resync answer', () => {
  it('is not lost: the page keeps asking for the list', async () => {
    let state = emptyState;
    // Page holds rev 5.
    state = reduce(state, { kind: 'loops', enabled: true, rev: 5, loops: [loop('l1', 'running')] });
    // Delta rev 6 is lost; rev 7 shows the gap.
    state = reduce(state, { kind: 'loops', enabled: true, delta: true, rev: 7, order: ['l1'], loops: [loop('l1', 'running')] });
    expect(state.loops.needsResync).toBe(true);
    // The resync's loopList is answered at rev 8 (host: remember_full); the loop then finishes and the host pushes delta rev 9,
    // which reaches the page before the loopList answer.
    let answer!: (v: LoopListAnswer) => void;
    let retried = 0;
    let settled = false;
    startLoopResync({
      callList: () => new Promise<LoopListAnswer>((resolve) => { answer = resolve; }),
      dispatchLoops: (msg) => { state = reduce(state, msg); },
      onSettled: () => { settled = true; },
      scheduleRetry: () => { retried += 1; },
      retryMs: 1,
    });
    state = reduce(state, { kind: 'loops', enabled: true, delta: true, rev: 9, order: ['l1'], loops: [loop('l1', 'passed')] });
    answer({ enabled: true, rev: 8, loops: [loop('l1', 'running')] } as LoopListAnswer);
    await Promise.resolve();
    await Promise.resolve();
    await new Promise((r) => setTimeout(r, 10));
    // The host's latest record says 'passed'; the page must show it or still be asking for the list.
    expect(state.loops.loops[0] && (state.loops.loops[0] as unknown as { state: string }).state === 'passed' || state.loops.needsResync === true).toBe(true);
  });
});
