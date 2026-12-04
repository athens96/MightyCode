import { useEffect, useRef, useState } from 'react';
import { useServices } from '../app/context';
import { roundsKey, turning, type LoopRoundsAnswer } from './rounds';
import type { LoopRecord } from './types';

/** How often a turn under way is read again. */
const EVERY = 4_000;

/** MC-151: the loop's rounds, read when its detail opens, as it moves, and while an agent's turn is under way. */
export function useLoopRounds(loop: LoopRecord): LoopRoundsAnswer | null {
  const { bridge } = useServices();
  const [answer, setAnswer] = useState<{ id: string; value: LoopRoundsAnswer; digest: string } | null>(null);
  const seqRef = useRef(0);
  const inFlightRef = useRef(false);
  const key = roundsKey(loop);
  const live = turning(loop);
  useEffect(() => {
    let there = true;
    inFlightRef.current = false;
    const read = (force = false) => {
      if (!force && typeof document !== 'undefined' && document.visibilityState === 'hidden') return;
      if (!force && inFlightRef.current) return;
      inFlightRef.current = true;
      const seq = ++seqRef.current;
      bridge.call<LoopRoundsAnswer | null>('loopRounds', { id: loop.id }).then(
        (value) => {
          if (seq === seqRef.current) inFlightRef.current = false;
          if (!there || seq !== seqRef.current || !value?.rounds) return;
          const digest = JSON.stringify(value);
          setAnswer((prev) => (prev && prev.id === loop.id && prev.digest === digest ? prev : { id: loop.id, value, digest }));
        },
        () => {
          if (seq === seqRef.current) inFlightRef.current = false;
        },
      );
    };
    read(true);
    const timer = live ? window.setInterval(() => read(false), EVERY) : undefined;
    const onVisible = () => {
      if (typeof document !== 'undefined' && document.visibilityState === 'visible') read(false);
    };
    if (live && typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', onVisible);
    }
    return () => {
      there = false;
      window.clearInterval(timer);
      if (live && typeof document !== 'undefined') {
        document.removeEventListener('visibilitychange', onVisible);
      }
    };
  }, [bridge, loop.id, key, live]);
  return answer?.id === loop.id ? answer.value : null;
}
