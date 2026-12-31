// MC-585: the work of every workspace as 작업 현황 and the sidebar's 지금 list draw it.
import { useMemo } from 'react';
import { useStoreSelector } from '../app/context';
import { useNow } from '../loops/useNow';
import { useReviewCount } from '../review/queue';
import { useShell } from '../shell/parts';
import { nowCounts, nowGroups } from './nowGroups';
import { useSeenFailures } from './seenFailures';

export function useNowGroups() {
  const shell = useShell();
  const { enabled, loops: all } = useStoreSelector((state) => state.loops);
  const seen = useSeenFailures();
  // With loops off, one that still runs is work all the same.
  const loops = useMemo(() => (enabled ? all : all.filter((loop) => loop.state === 'running')), [enabled, all]);
  const groups = useMemo(() => nowGroups(shell, loops, seen), [shell, loops, seen]);
  const approvals = shell?.automationApprovals ?? 0;
  const results = useReviewCount();
  const counts = useMemo(() => nowCounts(groups, { approvals, results }), [groups, approvals, results]);
  // A pane's clock comes with the frame; a loop's minutes are counted here.
  const now = useNow(loops.some((loop) => loop.state === 'running'), 15_000);
  return { shell, groups, approvals, results, counts, now };
}
