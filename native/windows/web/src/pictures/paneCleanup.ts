// Central per-pane memory cleanup (MC-303): releases object URLs, Shiki highlight cache entries,
// and Mighty diagram per-pane module state when a pane closes.
import { prunePaneHighlights, releasePaneHighlights } from '../conversation/codeHighlight';
import { prunePaneOutputs, releasePaneOutputs } from '../conversation/activityOutput';
import { prunePaneProgressState, releasePaneProgressState } from '../mighty/FlowParts';
import { prunePaneStepsState, releasePaneStepsState } from '../mighty/StepsPanel';
import { prunePaneObjectUrls, releasePaneObjectUrls } from './viewer';

export interface PaneCleanupCounts {
  objectUrls: number;
  highlights: number;
  progressStates?: number;
}

/** Minimal Store interface needed to observe session ID changes without coupling to store internals. */
export interface PaneStoreLike {
  getState(): { snapshot: { sessions: readonly { id: string }[] } | null };
  subscribe(listener: () => void): () => void;
}

/** Releases page-held resources owned by a single closed pane. */
export function releasePaneResources(paneId: string): PaneCleanupCounts {
  const objectUrls = releasePaneObjectUrls(paneId);
  const highlights = releasePaneHighlights(paneId);
  releasePaneProgressState(paneId);
  releasePaneStepsState(paneId);
  releasePaneOutputs(paneId);
  return { objectUrls, highlights };
}

/** Prunes page-held resources for every pane no longer present in `livePaneIds`. */
export function pruneClosedPaneResources(livePaneIds: ReadonlySet<string>): PaneCleanupCounts {
  const objectUrls = prunePaneObjectUrls(livePaneIds);
  const highlights = prunePaneHighlights(livePaneIds);
  const progressStates = prunePaneProgressState(livePaneIds) + prunePaneStepsState(livePaneIds);
  prunePaneOutputs(livePaneIds);
  return { objectUrls, highlights, progressStates };
}

interface StoreWatcher {
  refs: number;
  lastIds: Set<string> | null;
  lastKey: string;
  unsubscribe: () => void;
}

const storeWatchers = new WeakMap<PaneStoreLike, StoreWatcher>();

/**
 * Attaches at most ONE store subscription per `Store` instance (shared across all mounted views),
 * triggering `pruneClosedPaneResources` whenever any previously seen session ID leaves `snapshot.sessions`
 * (including simultaneous close + open where `sessions.length` stays unchanged).
 */
export function watchStorePaneCleanup(
  store: PaneStoreLike,
  onPrune: (livePaneIds: ReadonlySet<string>) => void = pruneClosedPaneResources,
): () => void {
  let watcher = storeWatchers.get(store);
  if (!watcher) {
    const initialSessions = store.getState().snapshot?.sessions;
    const initialIds = initialSessions ? initialSessions.map((s) => s.id) : null;
    const entry: StoreWatcher = {
      refs: 0,
      lastIds: initialIds ? new Set(initialIds) : null,
      lastKey: initialIds ? initialIds.join('\n') : '',
      unsubscribe: () => {},
    };
    entry.unsubscribe = store.subscribe(() => {
      const sessions = store.getState().snapshot?.sessions;
      if (!sessions) return;
      const ids = sessions.map((s) => s.id);
      const key = ids.join('\n');
      if (key === entry.lastKey && entry.lastIds !== null) return;
      const nextIds = new Set(ids);
      let anyClosed = false;
      if (entry.lastIds !== null) {
        for (const prevId of entry.lastIds) {
          if (!nextIds.has(prevId)) {
            anyClosed = true;
            break;
          }
        }
      }
      entry.lastIds = nextIds;
      entry.lastKey = key;
      if (anyClosed) onPrune(nextIds);
    });
    storeWatchers.set(store, entry);
    watcher = entry;
  }

  watcher.refs += 1;
  let released = false;
  return () => {
    if (released) return;
    released = true;
    const current = storeWatchers.get(store);
    if (!current) return;
    current.refs -= 1;
    if (current.refs <= 0) {
      current.unsubscribe();
      storeWatchers.delete(store);
    }
  };
}
