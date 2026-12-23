import { useCallback } from 'react';
import { useServices } from '../app/context';
import { closeLoopDetail } from '../loops/events';

/** Makes a pane the active one: drawn at once, then the host's SelectLayoutSession saves it. */
export function useChoosePane(): (id: string, method?: 'selectSession' | 'activatePane') => void {
  const { bridge, store } = useServices();
  return useCallback((id: string, method: 'selectSession' | 'activatePane' = 'selectSession') => {
    closeLoopDetail();
    store.dispatch({ kind: 'choose', paneId: id });
    // A choice the host turned down (a dialog was open) is forgotten after a while; one it took is forgotten as its state arrives.
    void bridge.call(method, { id }).catch(() => {}).finally(() => setTimeout(() => { if (store.getState().chosen === id) store.dispatch({ kind: 'choose', paneId: undefined }); }, 1500));
  }, [bridge, store]);
}
