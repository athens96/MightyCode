import type { PaneInfo } from '../shell/types';

type Source = Pick<PaneInfo, 'id' | 'attention'> & { waiting?: number };

export function waitingPanes<T extends Source>(panes: readonly T[] = []): T[] {
  return panes.filter((pane) => (pane.waiting ?? 0) > 0 || pane.attention?.kind === 'approval' || pane.attention?.kind === 'question');
}

// An answer removes its pane from the list. Never move keyboard focus to another agent's decision.
export function selectedWaiting<T extends Source>(panes: readonly T[], id: string | null): T | undefined {
  return waitingPanes(panes).find((pane) => pane.id === id);
}
