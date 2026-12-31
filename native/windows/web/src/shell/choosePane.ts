import { useCallback } from 'react';
import { useServices, type AppServices } from '../app/context';
import { closeLoopDetail } from '../loops/events';
import { useCall } from './parts';

/** Makes a pane the active one: drawn at once, then the host's SelectLayoutSession saves it. What covers the panes (a loop's detail,
 * 봇 현황) makes way, also when the pane was the active one already. */
export function choosePane({ bridge, store }: Pick<AppServices, 'bridge' | 'store'>, id: string, method: 'selectSession' | 'activatePane' = 'selectSession'): void {
  closeLoopDetail();
  store.dispatch({ kind: 'choose', paneId: id });
  // A choice the host turned down (a dialog was open) is forgotten after a while; one it took is forgotten as its state arrives.
  void bridge.call(method, { id }).catch(() => {}).finally(() => setTimeout(() => { if (store.getState().chosen === id) store.dispatch({ kind: 'choose', paneId: undefined }); }, 1500));
}

export function useChoosePane(): (id: string, method?: 'selectSession' | 'activatePane') => void {
  const { bridge, store } = useServices();
  return useCallback((id: string, method?: 'selectSession' | 'activatePane') => choosePane({ bridge, store }, id, method), [bridge, store]);
}

/** Brings 작업 현황 to the centre. What covers it (a loop's detail, 봇 현황) makes way, also when it was shown beneath already. */
export function useShowDashboard(): () => void {
  const call = useCall();
  return useCallback(() => { closeLoopDetail(); call('showDashboard'); }, [call]);
}
