import { describe, expect, it, vi } from 'vitest';
import { startVisibilitySync, type VisibilityEnv } from './visibility';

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
