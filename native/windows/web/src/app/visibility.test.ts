import { afterEach, describe, expect, it, vi } from 'vitest';
import { startVisibilitySync, startVisibleInterval, type VisibilityEnv } from './visibility';

describe('startVisibilitySync', () => {
  it('reports visibility transitions, deduplicates unchanged readings, and cleans up', () => {
    let isHidden = false;
    const listeners = new Set<() => void>();
    const fire = () => { for (const fn of listeners) fn(); };
    const env: VisibilityEnv = {
      hidden: () => isHidden,
      addListener(fn) {
        listeners.add(fn);
        return () => { listeners.delete(fn); };
      },
    };
    const reports: boolean[] = [];
    const stop = startVisibilitySync((hidden) => reports.push(hidden), env);
    expect(reports).toEqual([]);

    // Repeated unchanged reading does not report.
    fire();
    expect(reports).toEqual([]);

    isHidden = true;
    fire();
    fire();
    expect(reports).toEqual([true]);

    isHidden = false;
    fire();
    expect(reports).toEqual([true, false]);

    stop();
    expect(listeners.size).toBe(0);
  });

  it('reports immediately when the document starts hidden', () => {
    const report = vi.fn();
    const env: VisibilityEnv = {
      hidden: () => true,
      addListener: () => () => {},
    };
    startVisibilitySync(report, env);
    expect(report).toHaveBeenCalledTimes(1);
    expect(report).toHaveBeenCalledWith(true);
  });
});

describe('startVisibleInterval (MC-302)', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('pauses interval ticks while document is hidden and resumes immediately on show', () => {
    vi.useFakeTimers();
    const listeners = new Set<() => void>();
    let hidden = false;
    const fakeDocument = {
      get hidden() { return hidden; },
      get visibilityState() { return hidden ? 'hidden' : 'visible'; },
      documentElement: { dataset: {} as Record<string, string> },
      addEventListener(type: string, fn: () => void) { if (type === 'visibilitychange') listeners.add(fn); },
      removeEventListener(type: string, fn: () => void) { if (type === 'visibilitychange') listeners.delete(fn); },
    };
    const prevDoc = globalThis.document;
    (globalThis as { document?: unknown }).document = fakeDocument;
    try {
      const tick = vi.fn();
      const stop = startVisibleInterval(1000, tick, { immediate: true, runOnResume: true });
      expect(tick).toHaveBeenCalledTimes(1);

      vi.advanceTimersByTime(2000);
      expect(tick).toHaveBeenCalledTimes(3);

      // Hide document: pauses silently and marks data-page-hidden.
      hidden = true;
      for (const fn of listeners) fn();
      expect(fakeDocument.documentElement.dataset.pageHidden).toBe('true');

      vi.advanceTimersByTime(5000);
      expect(tick).toHaveBeenCalledTimes(3);

      // Show document: immediately ticks once and resumes interval.
      hidden = false;
      for (const fn of listeners) fn();
      expect(fakeDocument.documentElement.dataset.pageHidden).toBeUndefined();
      expect(tick).toHaveBeenCalledTimes(4);

      vi.advanceTimersByTime(2000);
      expect(tick).toHaveBeenCalledTimes(6);

      stop();
      expect(listeners.size).toBe(0);

      // Detaching while hidden must clear data-page-hidden so animations never stay stuck paused.
      hidden = true;
      const stopWhileHidden = startVisibleInterval(1000, tick);
      expect(fakeDocument.documentElement.dataset.pageHidden).toBe('true');
      stopWhileHidden();
      expect(fakeDocument.documentElement.dataset.pageHidden).toBeUndefined();
      expect(listeners.size).toBe(0);
    } finally {
      (globalThis as { document?: unknown }).document = prevDoc;
    }
  });
});
