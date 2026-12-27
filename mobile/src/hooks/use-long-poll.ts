import { useCallback, useEffect, useRef, useState } from 'react';
import { AppState } from 'react-native';
import { useFocusEffect } from 'expo-router';
import { describeError, isAbortError, needsRepair } from '@/api/client';
import { appForeground } from '@/api/relay/foreground';
import type { RelayState } from '@/api/relay/transport';
import { nextBackoff } from '@/lib/merge';
import { isFreshAnswer, relayCameBack } from '@/lib/resync';

function isAppActive(): boolean {
  const state = AppState?.currentState;
  return state === undefined ? true : state === 'active';
}

export interface LongPollOptions<T> {
  /** Poll only while true; also gates on screen focus. */
  enabled: boolean;
  fetchPage: (since: number | undefined, signal: AbortSignal) => Promise<T>;
  revisionOf: (data: T) => number;
  /** `fresh`: the host's whole current state rather than a step after ours (`isFreshAnswer`). */
  onData: (data: T, fresh: boolean) => void;
  /**
   * Optional push channel (the relay's `notify`). Calling back with a revision newer
   * than the one we are waiting on re-issues the request immediately instead of
   * waiting out the long poll.
   */
  subscribe?: (onChange: (revision: number) => void) => () => void;
  /** The tunnel's state (`MobileClient.onStateChange`); a reconnect starts the poll over. */
  watchLink?: (listener: (state: RelayState) => void) => () => void;
}

export interface LongPollHandle {
  error?: string;
  /** True until the first response of the current focus cycle arrives. */
  loading: boolean;
  needsRepair: boolean;
  /** True only after this focus cycle received a page on the current connection. */
  current: boolean;
  refresh: () => void;
}

/**
 * Drives a `since`/`wait` long-poll loop while the screen is focused, aborting the
 * in-flight request on blur and backing off exponentially on transport errors. It
 * starts over — one immediate, full read — when the app returns to the foreground and
 * when a lost tunnel is back, since nothing is pushed for what changed in between.
 */
export function useLongPoll<T>(options: LongPollOptions<T>): LongPollHandle {
  const { enabled, fetchPage, revisionOf, onData, subscribe, watchLink } = options;
  const [error, setError] = useState<string | undefined>(undefined);
  const [repairNeeded, setRepairNeeded] = useState(false);
  const [loading, setLoading] = useState(false);
  const [current, setCurrent] = useState(false);
  const linkReady = useRef(true);
  const cycle = useRef(0);
  const [generation, setGeneration] = useState(0);
  const [appActive, setAppActive] = useState<boolean>(() => isAppActive());

  const latest = useRef({ fetchPage, revisionOf, onData, subscribe });
  latest.current = { fetchPage, revisionOf, onData, subscribe };

  const refresh = useCallback(() => {
    // Reject an older reply that lands after a reconnect but before React has
    // cleaned up the previous poll. No stale page can enable a decision.
    cycle.current += 1;
    setCurrent(false);
    setGeneration((value) => value + 1);
  }, []);

  useEffect(() => {
    if (typeof AppState?.addEventListener !== 'function') return undefined;
    setAppActive(isAppActive());
    const subscription = AppState.addEventListener('change', (nextState) => {
      setAppActive(nextState === 'active');
    });
    return () => subscription?.remove?.();
  }, []);

  const active = enabled && appActive;

  useFocusEffect(
    useCallback(() => {
      if (!enabled) return undefined;
      const unsubscribeForeground = appForeground.subscribe(refresh);
      let link: RelayState | undefined;
      linkReady.current = true;
      const unsubscribeLink = watchLink?.((state) => {
        const cameBack = relayCameBack(link, state);
        link = state;
        linkReady.current = state === 'ready';
        if (!linkReady.current) setCurrent(false);
        if (cameBack) refresh();
      });
      return () => {
        setCurrent(false);
        unsubscribeForeground();
        unsubscribeLink?.();
      };
    }, [enabled, refresh, watchLink]),
  );

  useFocusEffect(
    useCallback(() => {
      if (!active) {
        setCurrent(false);
        setLoading(false);
        return undefined;
      }

      const started = cycle.current;
      let cancelled = false;
      let restarting = false;
      let controller: AbortController | undefined;
      let timer: ReturnType<typeof setTimeout> | undefined;
      const cursor: { since: number | undefined } = { since: undefined };

      const sleep = (ms: number) =>
        new Promise<void>((resolve) => {
          timer = setTimeout(resolve, ms);
        });

      setLoading(true);
      setRepairNeeded(false);

      // Abandon the waiting request and ask again; the host answers the old one at
      // its own pace and we drop that stale response by revision.
      const unsubscribe = latest.current.subscribe?.((revision) => {
        if (cancelled) return;
        if (cursor.since !== undefined && revision <= cursor.since) return;
        restarting = true;
        controller?.abort();
      });

      void (async () => {
        let backoff: number | undefined;

        while (!cancelled) {
          controller = new AbortController();
          try {
            const data = await latest.current.fetchPage(cursor.since, controller.signal);
            if (cancelled || started !== cycle.current) return;
            const revision = latest.current.revisionOf(data);
            const fresh = isFreshAnswer(cursor.since, revision);
            cursor.since = revision;
            latest.current.onData(data, fresh);
            setCurrent(linkReady.current);
            backoff = undefined;
            setError(undefined);
            setLoading(false);
          } catch (caught) {
            if (cancelled || started !== cycle.current) return;
            if (isAbortError(caught)) {
              if (!restarting) return;
              restarting = false;
              continue;
            }
            setLoading(false);
            setCurrent(false);
            setError(describeError(caught));
            if (needsRepair(caught)) {
              setRepairNeeded(true);
              return;
            }
            backoff = nextBackoff(backoff);
            await sleep(backoff);
            if (cancelled) return;
          }
        }
      })();

      return () => {
        cancelled = true;
        unsubscribe?.();
        if (timer) clearTimeout(timer);
        controller?.abort();
      };
      // Callbacks are read through `latest`, so identity changes do not restart the loop.
    }, [active, generation]),
  );

  return { error, loading, current: active && current && !loading, needsRepair: repairNeeded, refresh };
}
