// MC-299: the page's long tasks (100 ms or more) for the host's everyday perf.log line (perf_meter.rs `perfLongTasks`).
//
// WebView2 has the Long Tasks API ('longtask' entries), which sees every task. WebKit has none: there a 1 s timer measures how late it
// runs, and a lateness of 100 ms or more counts as one task of that length. That sees only the tasks running when the timer was due, so
// on the Mac the count is a lower bound and the longest a lower bound of the longest; the report says which it is (`sampled`).
// Nothing runs between tasks but that timer: the report goes out 10 s after the first task since the last one.
//
// MC-328: WebKit holds the timers of a window that is covered, minimised or on a sleeping display back to about 2 s while
// `document.hidden` stays false: every probe then reads as a task of about a second. The host drops reports from such times (it knows
// the window's occlusion, perf_meter.rs); here a run of THROTTLE_RUN or more probes late by THROTTLE_MIN_MS..THROTTLE_MAX_MS while the
// page has no focus is taken as that throttling and not counted. The first probes of a run wait to see whether the run goes on.

export const LONG_TASK_MS = 100;
export const REPORT_DELAY_MS = 10_000;
export const PROBE_MS = 1000;
/** A timer this late was a sleeping computer or a suspended page, not a task. */
export const PROBE_IGNORE_MS = 10_000;
/** A probe this late (ms), the page without focus, may be a throttled timer... */
export const THROTTLE_MIN_MS = 800;
export const THROTTLE_MAX_MS = 1400;
/** ...and this many of them in a row are. */
export const THROTTLE_RUN = 3;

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
  /** Whether the page has the keyboard focus (`document.hasFocus()`). */
  focused(): boolean;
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
    focused: () => (typeof document.hasFocus === 'function' ? document.hasFocus() : true),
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
    // The throttle-like probes of the run going on (held until the run is long enough or ends) and its length.
    let held: number[] = [];
    let run = 0;
    const tick = () => {
      const late = env.now() - due;
      if (env.hidden() || late >= PROBE_IGNORE_MS) {
        // A hidden page's timers are held back on purpose, and a computer asleep is no task.
        held = [];
        run = 0;
      } else if (!env.focused() && late >= THROTTLE_MIN_MS && late <= THROTTLE_MAX_MS) {
        run += 1;
        if (run < THROTTLE_RUN) held.push(late);
        else held = [];
      } else {
        if (run < THROTTLE_RUN) for (const ms of held) note(ms);
        held = [];
        run = 0;
        note(late);
      }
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
