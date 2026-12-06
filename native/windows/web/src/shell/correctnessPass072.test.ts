import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { LoopListAnswer, LoopRecord } from '../loops/types';
import { emptyState, reduce } from '../store/store';
import { startInitialLoopSync, startLoopResync } from './loopSync';

const loop = (id: string, title: string): LoopRecord => ({ id, title } as unknown as LoopRecord);

describe('correctness pass 0.7.2 loop resync fixes', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('retries crossed-gap loopList follow-up after transient rejection or empty reply until settled', async () => {
    let state = emptyState;
    let gapPending = false;
    let retryCount = 0;

    let resolveInitial!: (value: LoopListAnswer) => void;
    const initialPromise = new Promise<LoopListAnswer>((resolve) => {
      resolveInitial = resolve;
    });

    startInitialLoopSync({
      callList: () => initialPromise,
      getLoops: () => state.loops,
      dispatchLoops: (msg) => {
        state = reduce(state, msg);
      },
      onGapCrossed: () => {
        gapPending = true;
      },
    });

    // Delta arrives before initial loopList settles, flagging crossedLoopGap.
    state = reduce(state, { kind: 'loops', enabled: true, delta: true, rev: 7, order: ['l1'], loops: [loop('l1', 'fresh')] });
    resolveInitial({ enabled: true, rev: 6, loops: [loop('l1', 'stale')] });
    await Promise.resolve();
    await Promise.resolve();

    expect(gapPending).toBe(true);
    // The rev 6 list crossed the dropped rev 7 delta: the store keeps asking too.
    expect(state.loops.needsResync).toBe(true);

    let settled = false;
    // 1st attempt rejects, 2nd returns null/undefined, 3rd returns rev 7.
    let attempt = 0;
    const runAttempt = () =>
      startLoopResync({
        callList: () => {
          attempt += 1;
          if (attempt === 1) return Promise.reject(new Error('bridge busy'));
          if (attempt === 2) return Promise.resolve(null);
          return Promise.resolve({ enabled: true, rev: 7, loops: [loop('l1', 'fresh')] });
        },
        dispatchLoops: (msg) => {
          state = reduce(state, msg);
        },
        onSettled: () => {
          gapPending = false;
          settled = true;
        },
        scheduleRetry: () => {
          retryCount += 1;
          runAttempt();
        },
        retryMs: 1500,
      });

    runAttempt();
    await Promise.resolve();
    await Promise.resolve();
    expect(settled).toBe(false);

    vi.advanceTimersByTime(1500);
    await Promise.resolve();
    await Promise.resolve();
    expect(settled).toBe(false);

    vi.advanceTimersByTime(1500);
    await Promise.resolve();
    await Promise.resolve();
    expect(retryCount).toBe(2);
    expect(settled).toBe(true);
    expect(gapPending).toBe(false);
    expect(state.loops.rev).toBe(7);
    expect(state.loops.needsResync).toBeUndefined();
  });

  it('cancels in-flight initial loopList and pending resync retry on unmount cleanup', async () => {
    let state = emptyState;
    let gapCrossed = false;
    let resolveInitial!: (value: LoopListAnswer) => void;
    const initialCleanup = startInitialLoopSync({
      callList: () =>
        new Promise<LoopListAnswer>((resolve) => {
          resolveInitial = resolve;
        }),
      getLoops: () => state.loops,
      dispatchLoops: (msg) => {
        state = reduce(state, msg);
      },
      onGapCrossed: () => {
        gapCrossed = true;
      },
    });

    initialCleanup();
    resolveInitial({ enabled: true, rev: 4, loops: [loop('l1', 'ignored')] });
    await Promise.resolve();
    expect(state.loops.rev).toBeUndefined();
    expect(gapCrossed).toBe(false);

    let retries = 0;
    const resyncCleanup = startLoopResync({
      callList: () => Promise.reject(new Error('temporary')),
      dispatchLoops: () => {},
      onSettled: () => {},
      scheduleRetry: () => {
        retries += 1;
      },
      retryMs: 1500,
    });
    await Promise.resolve();
    await Promise.resolve();
    resyncCleanup();
    vi.advanceTimersByTime(5000);
    expect(retries).toBe(0);
  });
});
