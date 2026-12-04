// MC-141: what the loop driving a pane does now, for the rows that name the pane ('' for a pane no loop is driving).
import { useServices, useStoreSelector } from '../app/context';
import { activeLoopForPane, progressLine } from './model';
import { useNow } from './useNow';

/** Single-pane hook: subscribes only to the active loop of `paneId` and runs the 15s timer only when THAT pane's loop is running. */
export function useLoopLine(paneId: string): string {
  const { t } = useServices();
  const loop = useStoreSelector((state) => activeLoopForPane(state.loops.loops, paneId));
  const now = useNow(loop?.state === 'running' && !!loop.progress, 15_000);
  return loop ? progressLine(loop, t, now) : '';
}

export function useLoopLines(): (paneId: string) => string {
  const { t } = useServices();
  const loops = useStoreSelector((state) => state.loops.loops);
  const now = useNow(loops.some((loop) => loop.state === 'running' && !!loop.progress), 15_000);
  return (paneId) => {
    const loop = activeLoopForPane(loops, paneId);
    return loop ? progressLine(loop, t, now) : '';
  };
}
