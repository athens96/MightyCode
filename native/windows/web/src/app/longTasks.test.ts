import { describe, expect, it } from 'vitest';
import { LONG_TASK_MS, PROBE_MS, REPORT_DELAY_MS, startLongTaskReport, type LongTaskEnv, type LongTaskReport } from './longTasks';

/** A clock and timers the test moves by hand. */
function fakeEnv(longtask: boolean) {
  let now = 0;
  let hidden = false;
  let focused = true;
  let throttle = 0;
  let next = 1;
  const timers = new Map<number, { at: number; run: () => void }>();
  let onTask: ((ms: number) => void) | null = null;
  let disconnected = false;
  const env: LongTaskEnv = {
    observe(callback) {
      if (!longtask) return null;
      onTask = callback;
      return () => { disconnected = true; };
    },
    now: () => now,
    hidden: () => hidden,
    focused: () => focused,
    setTimer(run, ms) { const id = next++; timers.set(id, { at: now + ms + throttle, run }); return id; },
    clearTimer(timer) { timers.delete(timer as number); },
  };
  return {
    env,
    task: (ms: number) => onTask?.(ms),
    setHidden: (value: boolean) => { hidden = value; },
    setFocused: (value: boolean) => { focused = value; },
    /** Every timer set from now on runs `ms` late (WebKit holding back an occluded window's timers). */
    setThrottle: (ms: number) => { throttle = ms; },
    /** Moves the clock to `to`, running each timer due on the way at its time; `block` keeps the page busy from `at` for `ms`. */
    advance(to: number, block?: { at: number; ms: number }) {
      for (;;) {
        const due = [...timers.entries()].sort((a, b) => a[1].at - b[1].at)[0];
        if (!due || due[1].at > to) break;
        timers.delete(due[0]);
        let at = due[1].at;
        if (block && at >= block.at && at < block.at + block.ms) at = block.at + block.ms;
        now = Math.max(now, at);
        due[1].run();
      }
      now = Math.max(now, to);
    },
    pending: () => timers.size,
    /** When the next timer runs. */
    nextAt: () => Math.min(...[...timers.values()].map((t) => t.at)),
    disconnected: () => disconnected,
  };
}

describe('the page\'s long tasks', () => {
  it('reports the Long Tasks API\'s tasks of 100 ms or more once, after the delay, and starts over', () => {
    const fake = fakeEnv(true);
    const reports: LongTaskReport[] = [];
    const stop = startLongTaskReport((r) => reports.push(r), fake.env);
    expect(fake.pending()).toBe(0);
    fake.task(LONG_TASK_MS - 1);
    expect(fake.pending()).toBe(0);
    fake.task(120);
    fake.task(340.4);
    fake.advance(REPORT_DELAY_MS - 1);
    expect(reports).toEqual([]);
    fake.advance(REPORT_DELAY_MS);
    expect(reports).toEqual([{ count: 2, maxMs: 340, sampled: false }]);
    expect(fake.pending()).toBe(0);
    fake.task(150);
    fake.advance(3 * REPORT_DELAY_MS);
    expect(reports[1]).toEqual({ count: 1, maxMs: 150, sampled: false });
    stop();
    expect(fake.disconnected()).toBe(true);
  });

  it('measures a late timer where the engine has no Long Tasks API, but not while hidden or after a sleep', () => {
    const fake = fakeEnv(false);
    const reports: LongTaskReport[] = [];
    const stop = startLongTaskReport((r) => reports.push(r), fake.env);
    // The page is busy for 250 ms over the third tick.
    fake.advance(5 * PROBE_MS, { at: 3 * PROBE_MS - 50, ms: 250 });
    // Hidden: a late tick is the engine holding timers back.
    fake.setHidden(true);
    fake.advance(8 * PROBE_MS, { at: 7 * PROBE_MS, ms: 400 });
    fake.setHidden(false);
    // A computer asleep for a minute.
    fake.advance(9 * PROBE_MS, { at: 9 * PROBE_MS - 10, ms: 60_000 });
    fake.advance(80_000);
    expect(reports).toEqual([{ count: 1, maxMs: 200, sampled: true }]);
    stop();
    expect(fake.pending()).toBe(0);
  });

  it('does not count an unfocused window\'s throttled probes, but counts a short run of them and a focused page\'s', () => {
    const fake = fakeEnv(false);
    const reports: LongTaskReport[] = [];
    const stop = startLongTaskReport((r) => reports.push(r), fake.env);
    // Covered, the display asleep: every probe about 1.1 s late, for a minute.
    fake.setFocused(false);
    fake.setThrottle(1100);
    fake.advance(60_000);
    fake.setThrottle(0);
    fake.advance(60_000 + 3 * REPORT_DELAY_MS);
    expect(reports).toEqual([]);
    // Two late probes then an on-time one: a real pair of tasks, not a throttled run.
    fake.setThrottle(900);
    fake.advance(fake.nextAt()); // sets the first late timer
    fake.advance(fake.nextAt()); // late #1, sets the second
    fake.setThrottle(0);
    fake.advance(fake.nextAt()); // late #2
    const at = fake.nextAt();
    fake.advance(at); // on time: the two count
    fake.advance(at + 2 * REPORT_DELAY_MS);
    expect(reports).toEqual([{ count: 2, maxMs: 900, sampled: true }]);
    // The page in focus: a second-long task is a task, every time.
    fake.setFocused(true);
    fake.setThrottle(1100);
    fake.advance(at + 5 * PROBE_MS + 2 * REPORT_DELAY_MS + 4 * PROBE_MS);
    fake.setThrottle(0);
    fake.advance(400_000);
    expect(reports.length).toBe(2);
    expect(reports[1]?.maxMs).toBe(1100);
    stop();
  });
});
