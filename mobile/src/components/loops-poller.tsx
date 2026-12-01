import { useCallback, useEffect, useRef } from 'react';
import { ApiError, describeError, isAbortError, type MobileClient } from '@/api/client';
import { useCapabilities } from '@/hooks/use-capabilities';
import { hasCapability } from '@/lib/capabilities';
import { parseLoops } from '@/lib/loops';
import { useHostClient, useLiveStore } from '@/store/live';
import { registerLoopsRefresh, useLoopsStore } from '@/store/loops';

// Shared across co-mounted pollers (e.g. TabsLayout + LoopDetailScreen) so advancing `loopsRevision`
// sends one `GET /m1/loops` per host instead of duplicating E2EE requests.
const inFlightByHost = new Map<
  string,
  { client: MobileClient; revision: number | undefined; controller: AbortController }
>();
const fetchedByHost = new Map<string, { client: MobileClient; revision: number }>();

/**
 * MC-158: keeps one host's loops in the loops store — read once, then again whenever `/m1/state` advances `loopsRevision`,
 * every `everyMs` when requested, and whenever a screen calls `refreshLoops`. Hosts without the `loops` capability are
 * marked unsupported so the UI prompts for a desktop update.
 */
export function LoopsPoller({ hostId, everyMs }: { hostId: string; everyMs?: number }) {
  const client = useHostClient(hostId);
  const capabilities = useCapabilities(hostId, client);
  const known = useLiveStore((store) => store.capabilities[hostId] !== undefined);
  const revision = useLiveStore((store) => store.states[hostId]?.loopsRevision);
  const supported = hasCapability(capabilities, 'loops');
  const apply = useLoopsStore((store) => store.apply);
  const mark = useLoopsStore((store) => store.mark);
  const inflight = useRef<AbortController | null>(null);
  const revisionRef = useRef(revision);
  revisionRef.current = revision;

  const read = useCallback(
    (force = false) => {
      if (!client || !supported) return;
      const asked = revisionRef.current;
      if (!force) {
        const active = inFlightByHost.get(hostId);
        if (active && !active.controller.signal.aborted && active.client === client && active.revision === asked) {
          return;
        }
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
      if (inflight.current) {
        const prev = inflight.current;
        if (inFlightByHost.get(hostId)?.controller === prev) inFlightByHost.delete(hostId);
        prev.abort();
      }
      const controller = new AbortController();
      inflight.current = controller;
      inFlightByHost.set(hostId, { client, revision: asked, controller });
      mark(hostId, { loading: true });
      client
        .loops(controller.signal)
        .then((raw) => {
          if (controller.signal.aborted) return;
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
        })
        .catch((error: unknown) => {
          if (controller.signal.aborted || isAbortError(error)) return;
          if (error instanceof ApiError && error.status === 404) {
            mark(hostId, { loading: false, unsupported: true, error: undefined });
          } else {
            mark(hostId, { loading: false, error: describeError(error) });
          }
        })
        .finally(() => {
          if (inFlightByHost.get(hostId)?.controller === controller) inFlightByHost.delete(hostId);
          if (inflight.current === controller) inflight.current = null;
        });
    },
    [apply, client, hostId, mark, supported],
  );

  useEffect(() => {
    if (known && !supported) mark(hostId, { loading: false, unsupported: true, error: undefined });
  }, [hostId, known, mark, supported]);

  useEffect(() => {
    read(false);
  }, [read, revision]);

  useEffect(() => {
    if (!everyMs || !supported) return undefined;
    const timer = setInterval(() => read(true), everyMs);
    return () => clearInterval(timer);
  }, [everyMs, read, supported]);

  useEffect(() => registerLoopsRefresh(hostId, () => read(true)), [hostId, read]);
  useEffect(() => () => {
    if (inflight.current) {
      const prev = inflight.current;
      if (inFlightByHost.get(hostId)?.controller === prev) inFlightByHost.delete(hostId);
      prev.abort();
      inflight.current = null;
      mark(hostId, { loading: false });
    }
  }, [hostId, mark]);

  return null;
}
