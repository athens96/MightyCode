import { useEffect, useState } from 'react';
import { useServices } from '../app/context';
import { roundsKey, turning, type LoopRoundsAnswer } from './rounds';
import type { LoopRecord } from './types';

/** How often a turn under way is read again. */
const EVERY = 4_000;

/** MC-151: the loop's rounds, read when its detail opens, as it moves, and while an agent's turn is under way. */
export function useLoopRounds(loop: LoopRecord): LoopRoundsAnswer | null {
  const { bridge } = useServices();
  const [answer, setAnswer] = useState<{ id: string; value: LoopRoundsAnswer } | null>(null);
  const key = roundsKey(loop);
  const live = turning(loop);
  useEffect(() => {
    let there = true;
    const read = () => {
      bridge.call<LoopRoundsAnswer | null>('loopRounds', { id: loop.id }).then(
        (value) => { if (there && value?.rounds) setAnswer({ id: loop.id, value }); },
        () => {});
    };
    read();
    const timer = live ? window.setInterval(read, EVERY) : undefined;
    return () => { there = false; window.clearInterval(timer); };
  }, [bridge, loop.id, key, live]);
  return answer?.id === loop.id ? answer.value : null;
}
