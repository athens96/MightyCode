// MC-301 / MC-302: tracks document visibility (`document.hidden` / `visibilitychange`) both to
// tell the host to slow hidden pushes and to pause page timers/animations while the window is hidden.
import { useSyncExternalStore } from 'react';

export interface VisibilityEnv {
  hidden(): boolean;
  addListener(listener: () => void): () => void;
}

export function isPageHidden(): boolean {
  return typeof document !== 'undefined' && (document.hidden || document.visibilityState === 'hidden');
}

export function browserVisibilityEnv(): VisibilityEnv {
  return {
    hidden: isPageHidden,
    addListener(listener) {
      if (typeof document === 'undefined') return () => {};
      document.addEventListener('visibilitychange', listener);
      return () => document.removeEventListener('visibilitychange', listener);
    },
  };
}

function applyHiddenAttr(hidden: boolean): void {
  if (typeof document === 'undefined' || !document.documentElement) return;
  if (hidden) document.documentElement.dataset.pageHidden = 'true';
  else delete document.documentElement.dataset.pageHidden;
}

/** Reports visibility transitions to `report` (and immediately if initially hidden); returns a cleanup callback. */
export function startVisibilitySync(
  report: (hidden: boolean) => void,
  env: VisibilityEnv = browserVisibilityEnv(),
): () => void {
  let last = env.hidden();
  applyHiddenAttr(last);
  if (last) report(true);
  const onChange = () => {
    const next = env.hidden();
    if (next === last) return;
    last = next;
    applyHiddenAttr(next);
    report(next);
  };
  return env.addListener(onChange);
}

const pageListeners = new Set<() => void>();
let detachDocument: (() => void) | null = null;

function notifyVisibility(): void {
  applyHiddenAttr(isPageHidden());
  for (const listener of pageListeners) listener();
}

/** Subscribes to `document` visibility changes through a single shared listener. */
export function subscribePageVisibility(listener: () => void): () => void {
  pageListeners.add(listener);
  if (detachDocument === null && typeof document !== 'undefined') {
    applyHiddenAttr(isPageHidden());
    document.addEventListener('visibilitychange', notifyVisibility);
    detachDocument = () => {
      document.removeEventListener('visibilitychange', notifyVisibility);
      detachDocument = null;
    };
  }
  return () => {
    pageListeners.delete(listener);
    if (pageListeners.size === 0 && detachDocument !== null) {
      detachDocument();
    }
  };
}

const readVisible = (): boolean => !isPageHidden();
const serverVisible = (): boolean => true;

/** True while the page is visible (`document.visibilityState !== 'hidden'`). */
export function usePageVisible(): boolean {
  return useSyncExternalStore(subscribePageVisibility, readVisible, serverVisible);
}

/**
 * Runs a repeating interval only while `document` is visible, pausing silently (no React re-render)
 * when the window hides and calling `onTick` immediately when it becomes visible again.
 */
export function startVisibleInterval(
  everyMs: number,
  onTick: () => void,
  options: { immediate?: boolean; runOnResume?: boolean } = {},
): () => void {
  const { immediate = false, runOnResume = true } = options;
  let timer: ReturnType<typeof setInterval> | null = null;
  let wasHidden = isPageHidden();

  const stopTimer = () => {
    if (timer !== null) {
      clearInterval(timer);
      timer = null;
    }
  };
  const startTimer = () => {
    if (timer !== null) return;
    timer = setInterval(onTick, everyMs);
  };

  if (!wasHidden) {
    if (immediate) onTick();
    startTimer();
  }

  const unsubscribe = subscribePageVisibility(() => {
    const hidden = isPageHidden();
    if (hidden === wasHidden) return;
    wasHidden = hidden;
    if (hidden) {
      stopTimer();
    } else {
      if (runOnResume) onTick();
      startTimer();
    }
  });

  return () => {
    stopTimer();
    unsubscribe();
  };
}
