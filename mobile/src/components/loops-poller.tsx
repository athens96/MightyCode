import { useCallback, useEffect, useRef, useState } from 'react';
import { ApiError, describeError, isAbortError, type MobileClient } from '@/api/client';
import { useCapabilities } from '@/hooks/use-capabilities';
import { hasCapability } from '@/lib/capabilities';
import { parseLoops } from '@/lib/loops';
import { ReadTurn } from '@/lib/read-turn';
import { useHostClient, useLiveStore } from '@/store/live';
import { registerLoopsRefresh, useLoopsStore } from '@/store/loops';

// Shared across co-mounted pollers (e.g. TabsLayout + LoopDetailScreen) so advancing `loopsRevision`
// sends one `GET /m1/loops` per host instead of duplicating E2EE requests.
const inFlightByHost = new Map<
  string,
  { client: MobileClient; revision: number | undefined; controller: AbortController; turn: ReadTurn }
>();
const underWay = (hostId: string, client: MobileClient | undefined) => {
  const active = inFlightByHost.get(hostId);
  return active && !active.controller.signal.aborted && active.client === client ? active : undefined;
};
const fetchedByHost = new Map<string, { client: MobileClient; revision: number }>();

/**
 * MC-158: keeps one host's loops in the loops store — read once, then again whenever `/m1/state` advances `loopsRevision`,
 * every `everyMs` when requested, and whenever a screen calls `refreshLoops`. Hosts without the `loops` capability are
 * marked unsupported so the UI prompts for a desktop update. A read under way is never cut off by the next one (`ReadTurn`).
 */
export function LoopsPoller({ hostId, everyMs }: { hostId: string; everyMs?: number }) {
  const client = useHostClient(hostId);
  const capabilities = useCapabilities(hostId, client);
  const known = useLiveStore((store) => store.capabilities[hostId] !== undefined);
  const revision = useLiveStore((store) => store.states[hostId]?.loopsRevision);
  const supported = hasCapability(capabilities, 'loops');
  const apply = useLoopsStore((store) => store.apply);
  const mark = useLoopsStore((store) => store.mark);
  const [turn] = useState(() => new ReadTurn());
  const revisionRef = useRef(revision);
  revisionRef.current = revision;

  const read = useCallback(
    (force = false) => {
      if (!client || !supported) return;
      const asked = revisionRef.current;
      if (!force) {
        const active = underWay(hostId, client);
        if (active && active.revision === asked) return;
        const held = useLoopsStore.getState().hosts[hostId];
        const lastFetched = fetchedByHost.get(hostId);
        if (
          asked !== undefined &&
          held?.data !== undefined &&
          held.revision === asked &&
          lastFetched?.client === client &&
          lastFetched.revision === asked
        ) {
          return;
        }
      }
      if (turn.busy) {
        turn.after(() => read(force));
        return;
      }
      turn.start(async (controller) => {
        const { signal } = controller;
        const changes = useLoopsStore.getState().hosts[hostId]?.changes;
        inFlightByHost.set(hostId, { client, revision: asked, controller, turn });
        // A newer poller owns loading. A local action invalidates both answers and errors,
        // but the current read must still end its spinner before a queued refresh starts.
        const current = () => {
          if (signal.aborted || inFlightByHost.get(hostId)?.controller !== controller) return false;
          const held = useLoopsStore.getState().hosts[hostId];
          if (!held) return false;
          if (held.changes === changes) return true;
          mark(hostId, { loading: false });
          return false;
        };
        mark(hostId, { loading: true });
        try {
          const raw = await client.loops(signal);
          if (!current()) return;
          const parsed = parseLoops(raw);
          const heldRevision = useLoopsStore.getState().hosts[hostId]?.revision;
          const liveRevision = useLiveStore.getState().states[hostId]?.loopsRevision;
          // When a host restarts, `/m1/state` resets `loopsRevision` back to 1; clear the stale high
          // revision so the restarted host's fresh loops are not dropped as out-of-order.
          if (
            asked !== undefined &&
            liveRevision === asked &&
            heldRevision !== undefined &&
            asked < heldRevision
          ) {
            apply(hostId, parsed, undefined);
          }
          if (asked !== undefined) fetchedByHost.set(hostId, { client, revision: asked });
          apply(hostId, parsed, asked);
        } catch (error) {
          if (!current()) return;
          if (error instanceof ApiError && error.status === 404) {
            mark(hostId, { loading: false, unsupported: true, error: undefined });
          } else {
            mark(hostId, isAbortError(error) ? { loading: false } : { loading: false, error: describeError(error) });
          }
        } finally {
          if (inFlightByHost.get(hostId)?.controller === controller) inFlightByHost.delete(hostId);
        }
      });
    },
    [apply, client, hostId, mark, supported, turn],
  );

  useEffect(() => {
    if (known && !supported) mark(hostId, { loading: false, unsupported: true, error: undefined });
  }, [hostId, known, mark, supported]);

  // The screen leaves or its computer changes: the read under way is no longer the one to wait for.
  useEffect(() => () => {
    if (turn.stop() && inFlightByHost.get(hostId)?.turn === turn) {
      inFlightByHost.delete(hostId);
      mark(hostId, { loading: false });
    }
  }, [hostId, mark, read, turn]);

  useEffect(() => {
    read(false);
  }, [read, revision]);

  useEffect(() => {
    if (!everyMs || !supported) return undefined;
    const timer = setInterval(() => {
      if (!turn.busy && !underWay(hostId, client)) read(true);
    }, everyMs);
    return () => clearInterval(timer);
  }, [client, everyMs, hostId, read, supported, turn]);

  useEffect(() => registerLoopsRefresh(hostId, () => read(true)), [hostId, read]);

  return null;
}
