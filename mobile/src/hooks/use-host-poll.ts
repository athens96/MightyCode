import { useCallback, useEffect } from 'react';
import { AppState } from 'react-native';
import { peekHostConnection, type MobileClient } from '@/api/client';
import type { RelayState } from '@/api/relay/transport';
import type { MobileState } from '@/api/types';
import { useLongPoll } from '@/hooks/use-long-poll';
import { hasCapability } from '@/lib/capabilities';
import { t } from '@/lib/i18n';
import { disconnectGlance, observeGlance, stillPaired, syncGlanceCapability } from '@/store/glance';
import { useForgetRefusedSecret, useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';

/** One state long poll for the focused dashboard, computer or widget detail. No extra poll per widget. */
export function useHostPoll(hostId: string | undefined, client: MobileClient | undefined) {
  const applyState = useLiveStore((store) => store.applyState);
  const pairedAt = useHostsStore((store) => store.hosts.find((host) => host.id === hostId)?.pairedAt);
  const supportsGlance = useLiveStore((store) => !!hostId && hasCapability(store.capabilities[hostId], 'glance'));
  useEffect(() => {
    if (hostId && client && pairedAt) syncGlanceCapability(hostId, pairedAt, client);
  }, [client, hostId, pairedAt, supportsGlance]);
  const fetchPage = useCallback(
    (since: number | undefined, signal: AbortSignal) => {
      if (!client) return Promise.reject(new Error(t('phone.workspaces.hostNotFound.title')));
      return client.state({ since, wait: since === undefined ? 0 : 10, signal });
    },
    [client],
  );

  const onData = useCallback(
    (data: MobileState, fresh: boolean) => {
      if (!hostId || !client || !pairedAt || !stillPaired(hostId, pairedAt)) return;
      applyState(hostId, data, fresh);
      observeGlance(hostId, pairedAt, client, data, fresh);
      // Read only a ready pooled tunnel here. A reachability check must not start a second connection.
      const { status, refreshReachability } = useHostsStore.getState();
      const pooled = peekHostConnection(hostId);
      if (status[hostId]?.reachability !== 'online' && pooled?.state === 'ready' && pooled.info) {
        void refreshReachability(hostId, { quiet: true });
      }
    },
    [applyState, client, hostId, pairedAt],
  );

  const subscribe = useCallback(
    (onChange: (revision: number) => void) => {
      if (!client) return () => undefined;
      return client.onNotify((event) => {
        if (event.scope === 'state') onChange(event.revision);
      });
    },
    [client],
  );
  const watchLink = useCallback(
    (listener: (state: RelayState) => void) => client?.onStateChange((state) => {
      if (hostId && state === 'closed' && AppState.currentState === 'active') disconnectGlance(hostId);
      listener(state);
    }) ?? (() => undefined),
    [client, hostId],
  );
  const poll = useLongPoll<MobileState>({
    enabled: Boolean(client && hostId),
    fetchPage,
    revisionOf: (data) => data.revision,
    onData,
    subscribe,
    watchLink,
  });

  useEffect(() => {
    if (hostId && (poll.error || poll.needsRepair)) disconnectGlance(hostId, poll.needsRepair);
  }, [hostId, poll.error, poll.needsRepair]);
  useForgetRefusedSecret(hostId, poll.needsRepair, poll.error);
  return poll;
}
