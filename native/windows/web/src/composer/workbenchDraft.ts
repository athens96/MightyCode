import type { Store } from '../store/store';
import type { Target } from './DesignPreview';

export interface Plan {
  steps: { id: number; text: string }[];
  scope: string;
}
export interface Design {
  widget: boolean;
  layout: number;
  light: boolean;
  tool: string;
}
export interface Selection {
  source: string;
  studio?: Design & { text: string };
  sequence?: Plan & { text: string };
}
export type Mode = 'studio' | 'sequence';

export function draftText(selection: Selection): string {
  return [selection.source, selection.studio?.text, selection.sequence?.text]
    .filter(text => text !== undefined).join('\n\n');
}

// A tab can unmount its editor. Keep only its last applied choices, scoped to the page's store.
// Never try to parse a user's edits or infer ownership from translated headings.
const pages = new WeakMap<Store, Map<string, { target: Target; selection: Selection }>>();

export function recall(store: Store, target: Target, draft: string): Selection {
  const entry = pages.get(store)?.get(target.paneId);
  return entry && entry.target.workspaceId === target.workspaceId && entry.target.provider === target.provider
    && draftText(entry.selection) === draft ? entry.selection : { source: draft };
}

export function remember(store: Store, target: Target, selection: Selection) {
  let panes = pages.get(store);
  if (!panes) {
    const entries = new Map<string, { target: Target; selection: Selection }>();
    panes = entries;
    pages.set(store, entries);
    let sessions = store.getState().snapshot?.sessions;
    store.subscribe(() => {
      const next = store.getState().snapshot?.sessions;
      if (sessions === next) return;
      sessions = next;
      for (const id of entries.keys()) {
        if (!next?.some(session => session.id === id)) entries.delete(id);
      }
    });
  }
  if (selection.studio || selection.sequence) panes.set(target.paneId, { target, selection });
  else panes.delete(target.paneId);
}
