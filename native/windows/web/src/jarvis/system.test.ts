import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { translator } from '../i18n/locale';
import { briefing } from './briefing';
import { JarvisWindow } from './fullscreen';
import { gigabytes, monitor, percent, ratio, type SystemSample, type SystemState } from './system';

const sample: SystemSample = {
  cpuPercent: 30, memoryUsedBytes: 5, memoryTotalBytes: 10, diskFreeBytes: 10, diskTotalBytes: 50,
  uptimeSeconds: 18, batteryPercent: null, charging: null,
};

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('on-demand readings', () => {
  it('distinguishes valid zero readings from absent measurements', () => {
    expect(percent(0)).toBe('0%');
    expect(percent(null)).toBe('—');
    expect(percent(101)).toBe('—');
    expect(gigabytes(1.5e9)).toBe('1.5 GB');
    expect(gigabytes(64 * 2 ** 30, true)).toBe('64 GiB');
    expect(gigabytes(undefined)).toBe('—');
    expect(ratio(9, 30)).toBe(30);
    expect(ratio(0, 1)).toBe(0);
    expect(ratio(1, 0)).toBeNull();
    expect(ratio(10, 5)).toBeNull();
    expect(ratio(null, 5)).toBeNull();
  });

  it('avoids overlapping reads and ignores a result from before a minimise, sleep or mode exit', async () => {
    let hidden = true;
    let visibility = () => {};
    const detach = vi.fn();
    const pending: ((value: SystemSample) => void)[] = [];
    const read = vi.fn(() => new Promise<SystemSample>(resolve => pending.push(resolve)));
    const show = vi.fn();
    const stop = monitor(read, show, { hidden: () => hidden, addListener(listener) { visibility = listener; return detach; } });
    expect(read).not.toHaveBeenCalled();
    hidden = false; visibility();
    await vi.advanceTimersByTimeAsync(8000);
    hidden = true; visibility();
    hidden = false; visibility();
    expect(read).toHaveBeenCalledTimes(1);
    pending.shift()!(sample);
    await vi.advanceTimersByTimeAsync(1);
    expect(show).not.toHaveBeenCalled();
    expect(read).toHaveBeenCalledTimes(2);
    stop();
    pending.shift()!(sample);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(show).not.toHaveBeenCalled();
    expect(detach).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('clears old numbers after failure, recovers and bounds the sample history', async () => {
    const states: SystemState[] = [];
    const read = vi.fn(async () => sample).mockResolvedValueOnce(sample).mockRejectedValueOnce(new Error());
    const stop = monitor(read, s => states.push(s), { hidden: () => false, addListener: () => () => {} });
    await vi.advanceTimersByTimeAsync(4000 * 34);
    expect(states[0]?.history).toEqual([30]);
    expect(states[1]).toEqual({ failed: true, history: [] });
    expect(states[2]?.history).toEqual([30]);
    expect(states.at(-1)?.history).toHaveLength(30);
    stop();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('only reads known measurements and task totals aloud', () => {
    const brief = (data?: SystemSample) => briefing(translator([ko]), new Date(2026, 11, 13, 15, 45), 7, 4, data);
    expect(brief()).not.toContain('%');
    expect(brief(sample)).toContain('30%');
    expect(brief(sample)).toContain('50%');
    expect(brief(sample)).not.toContain('null');
    expect(brief({ ...sample, batteryPercent: 88 })).toContain('88%');
  });
});

describe('the main Mac window', () => {
  function mac(enabled = false, supported = true) {
    const sets: boolean[] = [];
    const request = vi.fn(async (next?: boolean) => {
      if (next != null) {
        sets.push(next);
        setTimeout(() => { enabled = next; }, 300);
      }
      return { supported, enabled: next ?? enabled };
    });
    return { request, sets, session: new JarvisWindow(request) };
  }

  it('returns a normal window to code even when closed during the animation', async () => {
    const { sets, session } = mac();
    const show = vi.fn();
    const leave = session.enter(show);
    await vi.advanceTimersByTimeAsync(20);
    expect(sets).toEqual([true]);
    leave();
    show.mockClear();
    await vi.runAllTimersAsync();
    expect(sets).toEqual([true, false]);
    expect(show).not.toHaveBeenCalled();
  });

  it('serializes quick switches, supports a manual change and leaves the window as requested', async () => {
    const { sets, session } = mac();
    session.enter(vi.fn())(); // StrictMode
    const leave = session.enter(vi.fn());
    await vi.runAllTimersAsync();
    expect(sets).toEqual([true]);
    session.toggle(); session.toggle();
    await vi.runAllTimersAsync();
    leave();
    await vi.runAllTimersAsync();
    expect(sets).toEqual([true, false]);
  });

  it.each([[true, true], [false, false]])('leaves a full or unsupported window alone (%s, %s)', async (enabled, supported) => {
    const { sets, session } = mac(enabled, supported);
    const leave = session.enter(vi.fn());
    await vi.runAllTimersAsync();
    leave();
    await vi.runAllTimersAsync();
    expect(sets).toEqual([]);
  });

  it('offers recovery after a failed transition with no unbounded retries', async () => {
    const request = vi.fn(async () => ({ supported: true, enabled: false }));
    const session = new JarvisWindow(request);
    const show = vi.fn();
    const leave = session.enter(show);
    await vi.runAllTimersAsync();
    expect(show).toHaveBeenLastCalledWith(expect.objectContaining({ failed: true }));
    leave();
    await vi.runAllTimersAsync();
    expect(request.mock.calls.length).toBeLessThan(14);
  });
});
