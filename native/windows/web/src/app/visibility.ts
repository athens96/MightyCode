// MC-301: tells the host when the page hides or shows (`document.hidden` / `visibilitychange`),
// so the host can slow pushes while hidden and send one catch-up flush when visible again.

export interface VisibilityEnv {
  hidden(): boolean;
  addListener(listener: () => void): () => void;
}

export function browserVisibilityEnv(): VisibilityEnv {
  return {
    hidden: () => typeof document !== 'undefined' && document.hidden,
    addListener(listener) {
      if (typeof document === 'undefined') return () => {};
      document.addEventListener('visibilitychange', listener);
      return () => document.removeEventListener('visibilitychange', listener);
    },
  };
}

/** Reports visibility transitions to `report` (and immediately if initially hidden); returns a cleanup callback. */
export function startVisibilitySync(
  report: (hidden: boolean) => void,
  env: VisibilityEnv = browserVisibilityEnv(),
): () => void {
  let last = env.hidden();
  if (last) report(true);
  const onChange = () => {
    const next = env.hidden();
    if (next === last) return;
    last = next;
    report(next);
  };
  return env.addListener(onChange);
}
