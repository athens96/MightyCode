import { useMemo } from 'react';
import { summarize } from '@/lib/glance/model';
import { useBotsStore } from '@/store/bots';
import { glanceHosts, useGlanceStore } from '@/store/glance';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { useLoopsStore } from '@/store/loops';

/** The home widget and its detail screens use the same authorized sources and task ordering. */
export function useGlance(now?: number) {
  const hosts = useHostsStore((s) => s.hosts);
  const keys = useHostsStore((s) => s.keys);
  const tokens = useHostsStore((s) => s.tokens);
  const status = useHostsStore((s) => s.status);
  const states = useLiveStore((s) => s.states);
  const capabilities = useLiveStore((s) => s.capabilities);
  const readings = useGlanceStore((s) => s.readings);
  const bots = useBotsStore((s) => s.hosts);
  const loops = useLoopsStore((s) => s.hosts);
  return useMemo(() => {
    const at = now ?? Date.now();
    const visible = glanceHosts({ hosts, keys, tokens, status }, { states, capabilities }, bots, loops, readings, at);
    return summarize(visible, at);
  }, [hosts, keys, tokens, status, states, capabilities, readings, bots, loops, now]);
}
