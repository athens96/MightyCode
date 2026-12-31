// MC-585: which of today's failures the person has looked at. One not opened yet needs the person; an opened one only ended.
import { useEffect, useSyncExternalStore } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { isPageHidden } from '../app/visibility';
import { keepPref, keptPref } from '../shell/botListPrefs';
import { activeSessionId, type StoreState } from '../store/store';
import type { SeenFailures } from './nowGroups';

const key = 'mighty.now.seenFailures';

function read(): SeenFailures {
  try {
    const kept: unknown = JSON.parse(keptPref(key) ?? '{}');
    if (!kept || typeof kept !== 'object') return {};
    return Object.fromEntries(Object.entries(kept).filter(([, at]) => typeof at === 'number'));
  } catch { return {}; }
}

let seen = read();
const listeners = new Set<() => void>();

const current = () => seen;
const subscribe = (listener: () => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; };

export function useSeenFailures(): SeenFailures {
  return useSyncExternalStore(subscribe, current, current);
}

export function markFailureSeen(paneId: string, failedAt: number, panes: readonly { id: string; failedAt?: number }[]) {
  if (seen[paneId] === failedAt) return;
  // Only the failures still there: the list never grows past today's.
  seen = { ...Object.fromEntries(panes.flatMap((pane) => (pane.failedAt !== undefined && seen[pane.id] === pane.failedAt ? [[pane.id, pane.failedAt]] : []))), [paneId]: failedAt };
  keepPref(key, JSON.stringify(seen));
  for (const listener of listeners) listener();
}

/** The failure on screen: the active pane's, unless 작업 현황 is over it. */
function shownFailure(state: StoreState): string | null {
  if (!state.shell || state.shell.dashboard) return null;
  const id = activeSessionId(state);
  const at = state.shell.panes?.find((pane) => pane.id === id)?.failedAt;
  return id && at !== undefined ? at + ' ' + id : null;
}

/** Marks the failure of the pane in front as looked at. `covered`: something else (a loop, 봇 현황) has the centre. */
export function useWatchFailures(covered: boolean) {
  const { store } = useServices();
  const shown = useStoreSelector(shownFailure);
  useEffect(() => {
    if (!shown || covered) return;
    const mark = () => {
      if (isPageHidden()) return;
      const [at, id] = shown.split(' ', 2) as [string, string];
      markFailureSeen(id, Number(at), store.getState().shell?.panes ?? []);
    };
    mark();
    document.addEventListener('visibilitychange', mark);
    return () => document.removeEventListener('visibilitychange', mark);
  }, [shown, covered, store]);
}
