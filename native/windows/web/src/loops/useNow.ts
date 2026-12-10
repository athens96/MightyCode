// MC-141 / MC-302: the time now, kept current only while something on screen counts it and the page is visible.
import { useEffect, useState } from 'react';
import { startVisibleInterval } from '../app/visibility';

export function useNow(active: boolean, everyMs: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    return startVisibleInterval(everyMs, () => setNow(Date.now()), { immediate: true, runOnResume: true });
  }, [active, everyMs]);
  return now;
}
