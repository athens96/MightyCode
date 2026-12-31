import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError, describeError, isAbortError } from '@/api/client';
import { useCapabilities } from '@/hooks/use-capabilities';
import { parseBots } from '@/lib/bots';
import { hasCapability } from '@/lib/capabilities';
import { ReadTurn } from '@/lib/read-turn';
import { registerBotsRefresh, useBotsStore } from '@/store/bots';
import { useHostClient, useLiveStore } from '@/store/live';

/**
 * MC-107: keeps one host's bots in the bots store — read once, then again whenever the host's `/m1/state` says its bots moved
 * (`botsRevision`, which the pane list's long poll brings), every `everyMs` when asked (a screen the list's poll does not cover), and
 * whenever a screen asks (`refreshBots`). A host that does not list the `bots` capability is marked unsupported, so the screen asks
 * for a desktop update instead of failing. A read under way is never cut off by the next one (`ReadTurn`). Draws nothing.
 */
export function BotsPoller({ hostId, everyMs }: { hostId: string; everyMs?: number }) {
  const client = useHostClient(hostId);
  const capabilities = useCapabilities(hostId, client);
  const known = useLiveStore((store) => store.capabilities[hostId] !== undefined);
  const revision = useLiveStore((store) => store.states[hostId]?.botsRevision);
  const supported = hasCapability(capabilities, 'bots');
  const connection = useBotsStore((store) => store.hosts[hostId]?.connection);
  const apply = useBotsStore((store) => store.apply);
  const mark = useBotsStore((store) => store.mark);
  const [turn] = useState(() => new ReadTurn());
  const revisionRef = useRef(revision);
  revisionRef.current = revision;

  const read = useCallback(() => {
    if (!client || !supported) return;
    if (turn.busy) {
      turn.after(read);
      return;
    }
    turn.start(async ({ signal }) => {
      const asked = revisionRef.current;
      // Another poller of this host may still be in flight when the socket comes back.
      const current = () => !signal.aborted && useBotsStore.getState().hosts[hostId]?.connection === connection;
      mark(hostId, { loading: true });
      try {
        const raw = await client.bots(signal);
        // MC-443: stamped with when it came, said while the computer cannot be reached.
        if (current()) apply(hostId, parseBots(raw), asked, Date.now());
      } catch (error) {
        if (!current()) return;
        // A host that answers 404 has no bot routes after all (an older build that listed something else).
        if (error instanceof ApiError && error.status === 404) mark(hostId, { loading: false, unsupported: true, error: undefined });
        else mark(hostId, isAbortError(error) ? { loading: false } : { loading: false, error: describeError(error) });
      }
    });
  }, [apply, client, connection, hostId, mark, supported, turn]);

  // An older desktop app: no bots to read; the screen says to update it.
  useEffect(() => {
    if (known && !supported) mark(hostId, { loading: false, unsupported: true, error: undefined });
  }, [hostId, known, mark, supported]);

  // The screen leaves, or its computer changes or comes back: the read under way is no longer the one to wait for.
  useEffect(() => () => {
    if (turn.stop()) mark(hostId, { loading: false });
  }, [hostId, mark, read, turn]);

  useEffect(() => {
    read();
  }, [read, revision]);

  useEffect(() => {
    if (!everyMs || !supported) return undefined;
    const timer = setInterval(() => {
      if (!turn.busy) read();
    }, everyMs);
    return () => clearInterval(timer);
  }, [everyMs, read, supported, turn]);

  useEffect(() => registerBotsRefresh(hostId, read), [hostId, read]);

  return null;
}
