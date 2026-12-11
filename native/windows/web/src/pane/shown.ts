import { createContext, useContext } from 'react';
import { useStoreSelector } from '../app/context';
import type { StoreState } from '../store/store';

/** Whether the pane around is the one its tab group shows (a pane behind another tab stays mounted, hidden). */
export const PaneShownContext = createContext(true);

/** Returns whether the enclosing pane is currently visible (not hidden behind another tab). */
export function usePaneShown(): boolean {
  return useContext(PaneShownContext);
}

/**
 * Pane-scoped store selector: skips store notifications while the pane is hidden behind another tab
 * (`PaneShownContext === false`) and catches up immediately when shown again.
 */
export function usePaneStoreSelector<T>(
  selector: (state: StoreState) => T,
  equals: (a: T, b: T) => boolean = Object.is,
): T {
  const shown = useContext(PaneShownContext);
  return useStoreSelector(selector, equals, !shown);
}
