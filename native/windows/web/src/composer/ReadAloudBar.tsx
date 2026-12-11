import { useCallback, useSyncExternalStore } from 'react';
import { useServices } from '../app/context';
import { isReadingAloudIn, stopReadAloud, subscribeReadAloud } from './readAloud';
import './readAloudBar.css';

/**
 * The stop bar of Read Answers Aloud (`MC-292`, `MC-323`): shown while `paneId`'s answer is being read, in the conversation and
 * in the Mighty view alike (`floating` lays it over the view's bottom edge). Its button stops the reading.
 */
export function ReadAloudBar({ paneId, floating = false }: { paneId: string; floating?: boolean }) {
  const { t } = useServices();
  const reading = useCallback(() => isReadingAloudIn(paneId), [paneId]);
  const shown = useSyncExternalStore(subscribeReadAloud, reading, reading);
  if (!shown) return null;
  return (
    <div className={'read-aloud-bar' + (floating ? ' read-aloud-bar-floating' : '')} data-testid="read-aloud-bar" role="status" aria-live="polite">
      <span className="read-aloud-dot" aria-hidden="true" />
      <span>{t('voice.readAloud.speaking')}</span>
      <button type="button" className="read-aloud-stop" data-testid="read-aloud-stop" onClick={() => stopReadAloud()}>
        {t('voice.readAloud.stop')}
      </button>
    </div>
  );
}
