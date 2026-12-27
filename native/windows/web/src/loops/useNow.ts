// MC-141 / MC-302: the time now, kept current only while something on screen counts it and the page is visible.
import { useEffect, useRef, useState } from 'react';
import { startVisibleInterval } from '../app/visibility';

export function useNow(active: boolean, everyMs: number): number {
  const [now, setNow] = useState(() => Date.now());
  const lastNow = useRef(now);
  useEffect(() => {
    if (!active) return;
    return startVisibleInterval(everyMs, () => {
      const next = Date.now();
      // Queueing the same timestamp can make React run the sidebar row twice on the next progress update.
      if (next === lastNow.current) return;
      lastNow.current = next;
      setNow(next);
    }, { immediate: true, runOnResume: true });
  }, [active, everyMs]);
  return now;
}
