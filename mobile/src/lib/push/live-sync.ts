import { isAgentIOPane, type MobileLoop, type MobileSessionDetail, type MobileState } from '@/api/types';
import { KEY_SEPARATOR } from '@/lib/keys';
import {
  buildLiveProgressFromLoop,
  buildLiveProgressFromSession,
  buildTrack,
  LIVE_NOTIFICATION_TAG,
  liveProgressSignature,
  MAX_LIVE_NOTIFICATIONS,
  progressReadoutFor,
  shortCriticalTextFor,
  stageCaptionFor,
  type LiveProgressSpec,
} from '@/lib/push/live-progress';

export interface LiveSyncSnapshot {
  hosts: ReadonlyArray<{ id: string; name: string }>;
  states: Readonly<Record<string, MobileState | undefined>>;
  details: Readonly<Record<string, MobileSessionDetail | undefined>>;
  loopsByHost: Readonly<Record<string, { data?: { loops: readonly MobileLoop[] } } | undefined>>;
  viewing: { storageId: string; sessionId: string } | null;
  enabled: boolean;
  isWorkspaceMuted: (storageId: string, workspaceId: string) => boolean;
}

export interface LiveSyncTransport {
  show(spec: LiveProgressSpec): Promise<void> | void;
  cancel(id: string, tag: string): Promise<void> | void;
  /** When a completed/failed result push settled the card `id` (it shows that result now); undefined when it did not. */
  settledAt?(id: string): number | undefined;
  /** A run that started after the result now owns the card `id`. */
  release?(id: string): void;
}

/**
 * Coordinates Android Uber/KakaoMap live-progress cards against the phone's live host stores
 * (`useLiveStore` + `useLoopsStore`):
 * - Collects active running/waiting sessions and running loops across paired hosts
 * - Skips the session currently open on screen and any muted workspace
 * - Prioritizes waiting items first, then active loops, then running sessions, capped cleanly
 *   at `MAX_LIVE_NOTIFICATIONS` so multi-agent workloads never spam the notification shade
 * - Deduplicates updates by `liveProgressSignature` and cancels finished/removed cards
 */
/** A card that did not change is shown again this often, so its timeout (`timeoutAfterMs`) never ends it while work runs. */
export const LIVE_SYNC_REFRESH_MS = 4 * 60_000;

export function createLiveProgressSync(
  transport: LiveSyncTransport,
  maxCards = MAX_LIVE_NOTIFICATIONS,
  now: () => number = Date.now,
) {
  const shown = new Map<string, string>();
  const shownAt = new Map<string, number>();
  const highWater = new Map<string, { percent: number; total?: number }>();

  /** Keeps an active card's progress bar gliding forward monotonically (never snapping backwards mid-run). */
  function stabilizeProgress(spec: LiveProgressSpec): LiveProgressSpec {
    const prev = highWater.get(spec.id);
    if (!prev || spec.phase === 'completed') return spec;
    // Allow exact step-based recalculation when the checklist expands/changes total steps.
    if (spec.step !== undefined && spec.total !== undefined && spec.total !== prev.total) {
      return spec;
    }
    if (spec.percent >= prev.percent) return spec;
    const clampedPercent = prev.percent;
    // A track of steps does not follow the percent; a plain bar does.
    const track = spec.steps.length === 0 ? buildTrack(spec.phase, clampedPercent) : undefined;
    return {
      ...spec,
      percent: clampedPercent,
      progressText: progressReadoutFor(spec.phase, clampedPercent, spec.step, spec.total),
      shortCriticalText: shortCriticalTextFor(spec.phase, clampedPercent, spec.step, spec.total),
      stageCaption: stageCaptionFor(spec.phase, clampedPercent, spec.step, spec.total),
      ...(track && { segments: track.segments, milestones: track.milestones, trackPercent: track.trackPercent }),
      data: {
        ...spec.data,
        percent: String(clampedPercent),
      },
    };
  }

  function collectDesired(snapshot: LiveSyncSnapshot): LiveProgressSpec[] {
    if (!snapshot.enabled) return [];

    const candidates: Array<{ priority: number; sortTime: string; spec: LiveProgressSpec }> = [];
    const loopPaneKeys = new Set<string>();

    for (const host of snapshot.hosts) {
      const state = snapshot.states[host.id];
      const hostName = state?.hostName || host.name;

      // 1. Active loops first (rich multi-phase / criteria progress tracks).
      const loops = snapshot.loopsByHost[host.id]?.data?.loops ?? [];
      for (const loop of loops) {
        if (loop.state !== 'running') continue;
        if (snapshot.isWorkspaceMuted(host.id, loop.workspaceId)) continue;
        if (
          snapshot.viewing !== null &&
          snapshot.viewing.storageId === host.id &&
          snapshot.viewing.sessionId === loop.paneId
        ) {
          continue;
        }
        const spec = buildLiveProgressFromLoop(host.id, hostName, loop);
        if (!spec) continue;
        loopPaneKeys.add(`${host.id}${KEY_SEPARATOR}${loop.paneId}`);
        candidates.push({
          priority: 1,
          sortTime: loop.startedAt ?? '',
          spec,
        });
      }

      if (!state) continue;

      // 2. Active running / waiting user sessions (skip panes already represented by a running loop).
      for (const session of state.sessions) {
        if (isAgentIOPane(session.kind)) continue;
        // A shell pane is "running" for as long as its command runs (a dev server for days): that is no agent's work.
        if (session.kind === 'shell') continue;
        if (snapshot.isWorkspaceMuted(host.id, session.workspaceId)) continue;
        if (
          snapshot.viewing !== null &&
          snapshot.viewing.storageId === host.id &&
          snapshot.viewing.sessionId === session.id
        ) {
          continue;
        }
        const detailKey = `${host.id}${KEY_SEPARATOR}${session.id}`;
        if (loopPaneKeys.has(detailKey)) continue;
        const spec = buildLiveProgressFromSession(host.id, state, session, snapshot.details[detailKey]);
        if (!spec) continue;
        candidates.push({
          priority: spec.phase === 'waiting' ? 0 : 2,
          sortTime: session.updatedAt,
          spec,
        });
      }
    }

    candidates.sort(
      (a, b) => a.priority - b.priority || b.sortTime.localeCompare(a.sortTime) || a.spec.id.localeCompare(b.spec.id),
    );
    return candidates.slice(0, Math.max(0, maxCards)).map((entry) => entry.spec);
  }

  async function reconcile(snapshot: LiveSyncSnapshot): Promise<{ shown: number; cancelled: number }> {
    const desired = collectDesired(snapshot);
    const desiredIds = new Set(desired.map((spec) => spec.id));
    let shownCount = 0;
    let cancelledCount = 0;

    for (const id of [...shown.keys()]) {
      if (desiredIds.has(id)) continue;
      if (transport.settledAt?.(id) !== undefined) {
        // A result push replaced this card with the run's result: it is not this sync's to take away any more.
        shown.delete(id);
        shownAt.delete(id);
        highWater.delete(id);
        continue;
      }
      try {
        await transport.cancel(id, LIVE_NOTIFICATION_TAG);
        shown.delete(id);
        shownAt.delete(id);
        highWater.delete(id);
        cancelledCount += 1;
      } catch {
        // Keep `id` tracked in `shown` so the next reconcile retries cancelling the stale card.
      }
    }

    for (const rawSpec of desired) {
      const settled = transport.settledAt?.(rawSpec.id);
      if (settled !== undefined) {
        // The host state still says running, but the result came first: keep the result unless this is a later run.
        if ((rawSpec.startedAtMs ?? 0) <= settled) {
          shown.delete(rawSpec.id);
          shownAt.delete(rawSpec.id);
          highWater.delete(rawSpec.id);
          continue;
        }
        transport.release?.(rawSpec.id);
        highWater.delete(rawSpec.id);
      }
      const spec = stabilizeProgress(rawSpec);
      const sig = liveProgressSignature(spec);
      if (shown.get(spec.id) === sig && now() - (shownAt.get(spec.id) ?? 0) < LIVE_SYNC_REFRESH_MS) continue;
      try {
        await transport.show(spec);
        shown.set(spec.id, sig);
        shownAt.set(spec.id, now());
        highWater.set(spec.id, { percent: spec.percent, total: spec.total });
        shownCount += 1;
      } catch {
        // Leave `shown` un-updated so a transient display error is retried on the next reconcile.
      }
    }

    return { shown: shownCount, cancelled: cancelledCount };
  }

  /** Takes the shown cards away, but for those `keep` names: they are only not this sync's any more. */
  async function clearAll(keep?: (id: string) => boolean): Promise<number> {
    const ids = [...shown.keys()];
    let cancelledCount = 0;
    for (const id of ids) {
      try {
        const kept = keep?.(id) === true;
        if (!kept) await transport.cancel(id, LIVE_NOTIFICATION_TAG);
        shown.delete(id);
        shownAt.delete(id);
        highWater.delete(id);
        if (!kept) cancelledCount += 1;
      } catch {
        // Keep failed IDs in `shown` so a subsequent clear/reconcile retries them.
      }
    }
    return cancelledCount;
  }

  return {
    reconcile,
    clearAll,
    activeIds: (): string[] => [...shown.keys()],
  };
}
