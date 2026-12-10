// Central per-pane memory cleanup (MC-303): releases object URLs, Shiki highlight cache entries,
// and Mighty diagram per-pane module state when a pane closes.
import { prunePaneHighlights, releasePaneHighlights } from '../conversation/codeHighlight';
import { prunePaneProgressState, releasePaneProgressState } from '../mighty/FlowParts';
import { prunePaneObjectUrls, releasePaneObjectUrls } from './viewer';

export interface PaneCleanupCounts {
  objectUrls: number;
  highlights: number;
  progressStates?: number;
}

/** Releases page-held resources owned by a single closed pane. */
export function releasePaneResources(paneId: string): PaneCleanupCounts {
  const objectUrls = releasePaneObjectUrls(paneId);
  const highlights = releasePaneHighlights(paneId);
  releasePaneProgressState(paneId);
  return { objectUrls, highlights };
}

/** Prunes page-held resources for every pane no longer present in `livePaneIds`. */
export function pruneClosedPaneResources(livePaneIds: ReadonlySet<string>): PaneCleanupCounts {
  const objectUrls = prunePaneObjectUrls(livePaneIds);
  const highlights = prunePaneHighlights(livePaneIds);
  const progressStates = prunePaneProgressState(livePaneIds);
  return { objectUrls, highlights, progressStates };
}
