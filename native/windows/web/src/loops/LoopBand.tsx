// MC-119: one-line band at the top of a pane driven by a running or paused loop.
// Derived from the loops list (paneId match + state running|paused; no pane.loopId field).
import { useEffect, useState } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { Icon } from '../icons/Icon';
import { openLoopDetail } from './events';
import {
  activeLoopForPane, criterionDetail, criterionTitle, drivenMinutes, firstFailingCriterion, formatMinutes, guardFlagWords, hasGuardFlags, iterationProgress, progressLine, ranLong, sanitizeDisplayText, unreadAgentNotesCount,
} from './model';
import { StatusGlyph } from '../shell/parts';
import { useNow } from './useNow';
import './loops.css';

export function LoopBand({ paneId }: { paneId: string }) {
  const { t, bridge } = useServices();
  const { enabled, loop } = useStoreSelector(
    (state) => ({
      enabled: state.loops.enabled,
      loop: activeLoopForPane(state.loops.loops, paneId),
    }),
    shallowEqual,
  );
  const [stopping, setStopping] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const now = useNow(loop?.state === 'running', 15_000);
  // A new loop in the pane starts with a clean band (no earlier loop's error or pending stop).
  const loopId = loop?.id;
  useEffect(() => {
    setError(null);
    setStopping(false);
  }, [loopId]);

  // MC-149: one that runs is shown, and can be stopped, when loops were turned off meanwhile.
  if (!loop || (!enabled && loop.state !== 'running')) return null;

  const { current, max } = iterationProgress(loop);
  const failing = firstFailingCriterion(loop);
  const guarded = hasGuardFlags(loop);
  // MC-141: what it does now; while the app checks, the bot itself is at rest and only this says the loop goes on.
  const doing = progressLine(loop, t, now);
  const safeTitle = sanitizeDisplayText(loop.title);
  const unreadNotes = unreadAgentNotesCount(loop);
  const latestUnread = unreadNotes > 0 ? [...(loop.agentNotes ?? [])].reverse().find((n) => !n.delivered) : undefined;
  const unreadPreview = latestUnread ? `${sanitizeDisplayText(latestUnread.from)}: ${sanitizeDisplayText(latestUnread.text)}` : t('loop.ui.notes.pending');

  const stop = async () => {
    if (stopping) return;
    setStopping(true);
    setError(null);
    try {
      await bridge.call('loopStop', { id: loop.id });
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setStopping(false);
    }
  };

  return (
    <div className={'loop-band' + (loop.state === 'paused' ? ' paused' : '')} data-testid="pane-loop-band" data-loop-id={loop.id}>
      {loop.state === 'running' ? <StatusGlyph tone="run" size={13} /> : <Icon name="refresh-cw" size={12} weight={2.2} className="loop-band-icon" />}
      <span className="loop-band-label">{t('loop.ui.band.label')}</span>
      <span className="loop-band-sep" aria-hidden="true">·</span>
      <span className="loop-band-title" title={safeTitle}>{safeTitle}</span>
      <span className="loop-band-sep" aria-hidden="true">·</span>
      <span className="loop-band-iter">{t('loop.ui.iterationRatio', { n: current, max })}</span>
      {doing && (
        <>
          <span className="loop-band-sep" aria-hidden="true">·</span>
          <span className="loop-band-doing" data-testid="pane-loop-band-doing" title={doing}>{doing}</span>
        </>
      )}
      {doing ? null : failing ? (
        <>
          <span className="loop-band-sep" aria-hidden="true">·</span>
          <span className="loop-band-fail" data-testid="pane-loop-band-fail" title={[criterionTitle(failing), criterionDetail(failing, t)].filter(Boolean).join('\n')}>
            ✗ {criterionTitle(failing)}
          </span>
        </>
      ) : guarded ? (
        <>
          <span className="loop-band-sep" aria-hidden="true">·</span>
          <span className="loop-band-fail guard" data-testid="pane-loop-band-guard">
            {guardFlagWords(loop.guard.flags[0]!, t)}
          </span>
        </>
      ) : null}
      {ranLong(loop, now) && (
        <>
          <span className="loop-band-sep" aria-hidden="true">·</span>
          <span className="loop-band-long" data-testid="pane-loop-band-long" title={t('loop.ui.long.banner', { time: formatMinutes(drivenMinutes(loop, now), t), set: formatMinutes(loop.limits.maxMinutes, t) })}>
            {t('loop.ui.long.short', { time: formatMinutes(drivenMinutes(loop, now), t) })}
          </span>
        </>
      )}
      {unreadNotes > 0 && (
        <>
          <span className="loop-band-sep" aria-hidden="true">·</span>
          <span className="loop-state-chip tone-run" data-testid="pane-loop-band-notes" title={unreadPreview}>
            <Icon name="message-square-text" size={10} weight={2} /> {unreadNotes}
          </span>
        </>
      )}
      <span className="loop-band-actions">
        {error && <span className="loop-band-err" role="alert">{error}</span>}
        <button
          type="button"
          className="link-button"
          data-testid="pane-loop-band-view"
          onClick={() => openLoopDetail(loop.id, true)}
        >
          {t('loop.ui.band.view')} →
        </button>
        <button
          type="button"
          className="loop-btn danger loop-band-stop"
          data-testid="pane-loop-band-stop"
          disabled={stopping}
          onClick={() => void stop()}
        >
          {t('loop.ui.action.stop')}
        </button>
      </span>
    </div>
  );
}
