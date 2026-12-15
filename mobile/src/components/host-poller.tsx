import { useEffect } from 'react';
import { useHostPoll } from '@/hooks/use-host-poll';
import { registerHostRefresh, useDashboardStore } from '@/store/dashboard';
import { useHostClient } from '@/store/live';

/**
 * Keeps one host's pane list in the live store while the tabs are on screen — the same
 * long poll the host screen runs, so "현황", "세션" and "알림" all read a current list.
 * It stops when a session or another stack screen covers the tabs (the poll follows
 * screen focus) and starts over with one full read when they come back. Draws nothing.
 */
export function HostPoller({ hostId }: { hostId: string }) {
  const client = useHostClient(hostId);
  const setPoll = useDashboardStore((store) => store.setPoll);
  const { loading, error, needsRepair, refresh } = useHostPoll(hostId, client);
  useEffect(() => {
    const status: { loading: boolean; error?: string; needsRepair: boolean } = { loading, needsRepair };
    if (error !== undefined) status.error = error;
    setPoll(hostId, status);
  }, [error, hostId, loading, needsRepair, setPoll]);
  useEffect(() => () => setPoll(hostId, undefined), [hostId, setPoll]);
  useEffect(() => registerHostRefresh(hostId, refresh), [hostId, refresh]);

  return null;
}
