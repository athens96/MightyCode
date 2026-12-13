import { useEffect, useState } from 'react';
import { useServices } from '../app/context';
import { browserVisibilityEnv, type VisibilityEnv } from '../app/visibility';
import { macHost } from '../shell/menu';

export interface SystemSample {
  cpuPercent: number | null;
  memoryUsedBytes: number | null;
  memoryTotalBytes: number | null;
  diskFreeBytes: number | null;
  diskTotalBytes: number | null;
  uptimeSeconds: number | null;
  batteryPercent: number | null;
  charging: boolean | null;
}

export interface SystemState {
  sample?: SystemSample;
  history: readonly (number | null)[];
  failed: boolean;
}

export function ratio(part?: number | null, total?: number | null) {
  return typeof part === 'number' && typeof total === 'number' && total > 0 && part >= 0 && part <= total
    ? 100 * part / total : null;
}

export function percent(value?: number | null) {
  return typeof value === 'number' && value >= 0 && value <= 100 ? Math.round(value) + '%' : '—';
}

export function gigabytes(bytes?: number | null, binary = false) {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return '—';
  const gb = bytes / (binary ? 2 ** 30 : 1e9);
  return gb.toFixed(gb < 100 && !Number.isInteger(gb) ? 1 : 0) + (binary ? ' GiB' : ' GB');
}

// Don't retain a sample after a failure, join the graph over a sleep, or start a second read behind a slow one.
export function monitor(read: () => Promise<SystemSample>, show: (state: SystemState) => void, env: VisibilityEnv) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;
  let generation = 0;
  let reading = false;
  let history: (number | null)[] = [];
  let last = 0;
  const sample = async () => {
    if (disposed || reading || env.hidden()) return;
    reading = true;
    const run = generation;
    try {
      const data = await read();
      if (!disposed && run === generation && !env.hidden()) {
        const now = Date.now();
        if (now - last > 10_000 || data.cpuPercent == null) history = [];
        last = now;
        history = [...history.slice(-29), data.cpuPercent];
        show({ sample: data, history, failed: false });
      }
    } catch {
      if (!disposed && run === generation && !env.hidden()) {
        history = [];
        show({ history, failed: true });
      }
    } finally {
      reading = false;
      if (!disposed && !env.hidden()) timer = setTimeout(sample, run === generation ? 4000 : 0);
    }
  };
  const stop = env.addListener(() => {
    generation++;
    clearTimeout(timer);
    history = [];
    if (!env.hidden()) void sample();
  });
  void sample();
  return () => {
    disposed = true;
    clearTimeout(timer);
    stop();
  };
}

export function useSystem(): SystemState {
  const { bridge } = useServices();
  const [state, set] = useState<SystemState>({ history: [], failed: false });
  useEffect(() => {
    if (!macHost()) return;
    return monitor(() => bridge.call<SystemSample>('jarvisSystem'), set, browserVisibilityEnv());
  }, [bridge]);
  return state;
}
