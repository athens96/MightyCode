import { useMemo } from 'react';
import type { MobileBotApproval, MobileState } from '@/api/types';
import { waitingCount } from '@/lib/bots';
import { buildAttentionList, summarizeActions } from '@/lib/dashboard';
import { useBotsStore, type BotsByHost } from '@/store/bots';
import { useDashboardStore, type HostPollStatus } from '@/store/dashboard';
import { useHostsStore, type HostStatus } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useStoredStore } from '@/store/stored';

export interface BotRequest {
  key: string;
  hostId: string;
  hostName: string;
  approval: MobileBotApproval;
}

/** Only a fresh answer on a working link can say a request is still there. */
function connected(poll?: HostPollStatus, status?: HostStatus): boolean {
  const reach = status?.reachability;
  return !!poll?.current && !poll.needsRepair && !poll.error &&
    reach !== 'offline' && reach !== 'unauthorized' && reach !== 'relay-offline';
}

function hostWork(
  hosts: readonly { id: string; name: string }[],
  live: Readonly<Record<string, MobileState>>,
  polls: Readonly<Record<string, HostPollStatus>>,
  status: Readonly<Record<string, HostStatus>>,
  bots: Readonly<BotsByHost>,
) {
  const current: Record<string, MobileState> = {};
  const checking: string[] = [];
  const approvals: BotRequest[] = [];
  let botsBadge = 0;
  for (const host of hosts) {
    const state = live[host.id];
    if (!state || !connected(polls[host.id], status[host.id])) {
      checking.push(state?.hostName || host.name);
      continue;
    }
    current[host.id] = state;
    // Ignore an old approval between a state update and the matching bot list arriving.
    const bot = bots[host.id];
    if (!bot?.data || bot.rechecking || bot.error || bot.unsupported || bot.revision !== state.botsRevision) continue;
    const unique = [...new Map(bot.data.approvals.map((request) => [request.id, request])).values()];
    botsBadge += waitingCount({ ...bot.data, approvals: unique });
    for (const approval of unique) {
      approvals.push({
        key: JSON.stringify([host.id, approval.id]),
        hostId: host.id,
        hostName: state.hostName || host.name,
        approval,
      });
    }
  }
  return { hosts, live, current, botsBadge, checking, approvals };
}

/** Keep the same approvals on the Bots and Alerts tabs without sorting conversations on the Bots tab. */
export function useHostWork() {
  const hosts = useHostsStore((s) => s.hosts);
  const status = useHostsStore((s) => s.status);
  const live = useLiveStore((s) => s.states);
  const polls = useDashboardStore((s) => s.polls);
  const bots = useBotsStore((s) => s.hosts);
  return useMemo(() => hostWork(hosts, live, polls, status, bots), [hosts, live, polls, status, bots]);
}

/** One source for the dashboard, the alerts list and the badge. No additional polling. */
export function useMyWork() {
  const work = useHostWork();
  const stored = useStoredStore((s) => s.state);
  return useMemo(() => {
    const { hosts, live, current, botsBadge, checking, approvals } = work;
    const shown = Object.fromEntries(hosts.map(({ id }) => [id, live[id] ?? stored[id]?.data]));
    const items = buildAttentionList(hosts, shown);
    const action = items.filter((item) => current[item.hostId] && (item.reason === 'question' || item.reason === 'permission'));
    // Cached results are still useful to read. They never contribute to the badge.
    const outcome = items.filter((item) => item.reason === 'error' || item.reason === 'finished');
    const summary = summarizeActions(action);
    return { current, botsBadge, checking, approvals, action, outcome, summary };
  }, [work, stored]);
}
