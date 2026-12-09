// MC-299: the page's long tasks (100 ms or more) for the host's everyday perf.log line (perf_meter.rs `perfLongTasks`).
//
// WebView2 has the Long Tasks API ('longtask' entries), which sees every task. WebKit has none: there a 1 s timer measures how late it
// runs, and a lateness of 100 ms or more counts as one task of that length. That sees only the tasks running when the timer was due, so
// on the Mac the count is a lower bound and the longest a lower bound of the longest; the report says which it is (`sampled`).
// Nothing runs between tasks but that timer: the report goes out 10 s after the first task since the last one.

export const LONG_TASK_MS = 100;
export const REPORT_DELAY_MS = 10_000;
export const PROBE_MS = 1000;
/** A timer this late was a sleeping computer or a suspended page, not a task. */
export const PROBE_IGNORE_MS = 10_000;

export interface LongTaskReport {
  count: number;
  maxMs: number;
  sampled: boolean;
}

export interface LongTaskEnv {
  /** Starts the Long Tasks API's observer, or answers null where the engine has none. */
  observe(onTask: (ms: number) => void): (() => void) | null;
  now(): number;
  hidden(): boolean;
  setTimer(run: () => void, ms: number): unknown;
  clearTimer(timer: unknown): void;
}

export function browserEnv(): LongTaskEnv {
  return {
    observe(onTask) {
      if (typeof PerformanceObserver === 'undefined' || !PerformanceObserver.supportedEntryTypes?.includes('longtask')) return null;
      try {
        const observer = new PerformanceObserver((list) => { for (const entry of list.getEntries()) onTask(entry.duration); });
        observer.observe({ type: 'longtask' });
        return () => observer.disconnect();
      } catch {
        return null;
      }
    },
    now: () => performance.now(),
    hidden: () => document.hidden,
    setTimer: (run, ms) => setTimeout(run, ms),
    clearTimer: (timer) => clearTimeout(timer as ReturnType<typeof setTimeout>),
  };
}

/** Reports the page's long tasks to `report` until the returned function is called. */
export function startLongTaskReport(report: (r: LongTaskReport) => void, env: LongTaskEnv = browserEnv()): () => void {
  let count = 0;
  let maxMs = 0;
  let flush: unknown = null;
  let probe: unknown = null;
  let stopped = false;
  let sampled = false;
  const note = (ms: number) => {
    if (stopped || !(ms >= LONG_TASK_MS)) return;
    count += 1;
    maxMs = Math.max(maxMs, ms);
    if (flush !== null) return;
    flush = env.setTimer(() => {
      flush = null;
      const out = { count, maxMs: Math.round(maxMs), sampled };
      count = 0;
      maxMs = 0;
      report(out);
    }, REPORT_DELAY_MS);
  };
  const stopObserving = env.observe(note);
  if (stopObserving === null) {
    sampled = true;
    let due = env.now() + PROBE_MS;
    const tick = () => {
      const late = env.now() - due;
      // A hidden page's timers are held back on purpose: not a task.
      if (!env.hidden() && late < PROBE_IGNORE_MS) note(late);
      due = env.now() + PROBE_MS;
      if (!stopped) probe = env.setTimer(tick, PROBE_MS);
    };
    probe = env.setTimer(tick, PROBE_MS);
  }
  return () => {
    stopped = true;
    stopObserving?.();
    if (probe !== null) env.clearTimer(probe);
    if (flush !== null) env.clearTimer(flush);
  };
}
