// MC-526: 다음 루프 개선. The one point a finished loop taught waits here for the person (save, edit or drop), beside the points the loop
// was given and the ones saved for the project's next loops. Uniform borders; the state is a dot and a chip in the head.
import { useCallback, useEffect, useRef, useState } from 'react';
import { useServices } from '../app/context';
import { useOffers } from '../app/offers';
import { Icon } from '../icons/Icon';
import type { Translate } from '../i18n/locale';
import { judgeName, lensWords, sanitizeDisplayText } from './model';
import type { LoopPointFact, LoopPointsAnswer, LoopPointTally, LoopRecord } from './types';

/** The host cuts a point's situation and action at this length. */
const POINT_CHARS = 400;

const said = (failure: unknown) => (failure instanceof Error ? failure.message : String(failure));

export interface LoopPoints {
  answer: LoopPointsAnswer | null;
  busy: boolean;
  error: string | null;
  /** Switches a saved point on or off, or deletes it (`on` left out). */
  change: (pointId: string, on?: boolean) => void;
}

/** The saved points of a workspace's project, read again when `version` moves; an empty workspace has none. */
export function useLoopPoints(workspaceId: string, version = ''): LoopPoints {
  const { bridge } = useServices();
  const [answer, setAnswer] = useState<LoopPointsAnswer | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Only the last call's answer counts: an older one tells of another workspace, or of before a change.
  const last = useRef(0);

  const read = useCallback(async (method: string, args: Record<string, unknown>) => {
    const mine = ++last.current;
    try {
      const next = await bridge.call<LoopPointsAnswer | null>(method, args);
      if (last.current === mine) {
        setAnswer(next?.points ? next : null);
        setError(null);
      }
    } catch (failure) {
      if (last.current === mine) setError(said(failure));
    } finally {
      if (last.current === mine) setBusy(false);
    }
  }, [bridge]);

  useEffect(() => { setAnswer(null); }, [workspaceId]);
  useEffect(() => {
    if (workspaceId) void read('loopPoints', { workspaceId });
    return () => { last.current += 1; };
  }, [workspaceId, version, read]);

  const change = (pointId: string, on?: boolean) => {
    setBusy(true);
    void read(on === undefined ? 'loopPointDelete' : 'loopPointSet', { workspaceId, pointId, ...(on === undefined ? {} : { on }) });
  };
  return { answer, busy, error, change };
}

/** One fact in the person's words. */
export function pointFactWords(fact: LoopPointFact, t: Translate): string {
  const text = sanitizeDisplayText(fact.text);
  if (fact.kind === 'judge') return t('loop.ui.point.fact.judge', { n: fact.n, reason: text });
  if (fact.kind === 'improvement') return t('loop.ui.point.fact.improvement', { n: fact.n, lens: lensWords(text, t) });
  const failed = t('loop.ui.point.fact.criterion', { n: fact.n, title: text || (fact.criterion ?? '') });
  return fact.times > 1 ? `${failed} (${t('loop.ui.point.fact.times', { count: fact.times })})` : failed;
}

/** Repairs and refusals of one loop on average, to one decimal. */
function tallyWords(key: string, tally: LoopPointTally, t: Translate): string {
  const each = (total: number) => String(Math.round((total / tally.loops) * 10) / 10);
  return t(key, { loops: tally.loops, repairs: each(tally.repairs), rejections: each(tally.rejections) });
}

/** The project's saved points, folded: each can be switched off or deleted. */
export function SavedLoopPoints({ points }: { points: LoopPoints }) {
  const { t } = useServices();
  const { answer, busy, error, change } = points;
  // A change that failed leaves the list as it was, to try again.
  const failed = error && <div className="loop-detail-error" role="alert">{error}</div>;
  if (!answer || answer.points.length === 0) return failed || null;
  const { with: given, without } = answer.comparison;
  return (
    <>
      {failed}
      <details className="loop-points-block" data-testid="loop-points-saved">
        <summary>{t('loop.ui.point.saved', { count: answer.points.length })}</summary>
        <ul className="loop-notes-list">
          {answer.points.map((point) => {
            const text = sanitizeDisplayText(point.text);
            return (
              <li key={point.id} className="loop-note-row" data-testid="loop-point-saved">
                <p className="loop-note-text">{text}</p>
                <div className="loop-point-actions">
                  <label className="loop-create-lens">
                    <input type="checkbox" role="switch" checked={point.on} disabled={busy} aria-label={t('loop.ui.point.toggle', { text })}
                      onChange={(event) => change(point.id, event.currentTarget.checked)} />
                    <span>{point.given ? t('loop.ui.point.given') : point.on ? t('loop.ui.point.waits', { most: answer.most }) : t('loop.ui.point.off')}</span>
                  </label>
                  <span className="spacer" />
                  <button type="button" className="loop-btn danger" disabled={busy} aria-label={t('loop.ui.point.deleteLabel', { text })}
                    onClick={() => change(point.id)}>
                    {t('loop.ui.point.delete')}
                  </button>
                </div>
              </li>
            );
          })}
        </ul>
        {given.loops > 0 && without.loops > 0 && (
          <p className="loop-create-hint" data-testid="loop-points-compare">
            {tallyWords('loop.ui.point.compareWith', given, t)}<br />
            {tallyWords('loop.ui.point.compareWithout', without, t)}<br />
            {t('loop.ui.point.compareHint')}
          </p>
        )}
      </details>
    </>
  );
}

/** In a finished loop's report: its point, the points it was given and the saved ones. Nothing when it has neither. */
export function LoopPointsCard({ loop }: { loop: LoopRecord }) {
  const { t, bridge } = useServices();
  const offers = useOffers();
  const point = loop.nextLoopPoint;
  const waiting = point?.state === 'proposed';
  const saved = point?.state === 'saved';
  const used = loop.usedPoints ?? [];
  const shown = waiting || saved || used.length > 0;
  const points = useLoopPoints(shown ? loop.workspaceId : '', point?.state ?? '');
  const [edit, setEdit] = useState<{ situation: string; action: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // A point found anew (the loop went on and ended again) is not the one being edited.
  useEffect(() => { setEdit(null); setError(null); }, [point?.at, point?.state]);
  if (!shown) return null;

  const text = edit ?? { situation: point?.situation ?? '', action: point?.action ?? '' };
  const send = async (method: 'loopPointSave' | 'loopPointDrop') => {
    setBusy(true);
    setError(null);
    try {
      await bridge.call(method, { id: loop.id, ...(method === 'loopPointSave' ? text : {}) });
    } catch (failure) {
      setError(said(failure));
    } finally {
      setBusy(false);
    }
  };
  const field = (name: 'situation' | 'action') => {
    const label = t(`loop.ui.point.${name}`);
    return (
      <>
        <dt>{label}</dt>
        <dd>
          {edit ? (
            <textarea className="loop-create-textarea loop-point-edit" data-testid={`loop-point-${name}`} rows={2} maxLength={POINT_CHARS}
              value={edit[name]} disabled={busy} aria-label={label} onChange={(event) => setEdit({ ...edit, [name]: event.target.value })} />
          ) : sanitizeDisplayText(text[name])}
        </dd>
      </>
    );
  };

  return (
    <section className="loop-report-card" data-testid="loop-points">
      <div className="loop-report-card-head">
        {waiting && <span className="loop-dot tone-wait" aria-hidden="true" />}
        <Icon name="lightbulb" size={14} weight={1.9} className="loop-report-card-icon" />
        <h3 className="loop-report-card-title">{t('loop.ui.point.title')}</h3>
        <span className="spacer" />
        {waiting && <span className="loop-state-chip tone-wait">{t('loop.ui.point.chip.waiting')}</span>}
        {saved && <span className="loop-state-chip tone-done">{t('loop.ui.point.chip.saved')}</span>}
      </div>
      {(waiting || saved) && (
        <>
          <p className="loop-create-hint">{t(waiting ? 'loop.ui.point.intro' : 'loop.ui.point.savedNote')}</p>
          <dl className="loop-point-fields">
            {field('situation')}
            {field('action')}
            {(point?.evidence ?? []).length > 0 && (
              <>
                <dt>{t('loop.ui.point.evidence')}</dt>
                <dd>
                  <ul className="loop-point-facts">
                    {(point?.evidence ?? []).map((fact, index) => <li key={index}>{pointFactWords(fact, t)}</li>)}
                  </ul>
                </dd>
              </>
            )}
          </dl>
        </>
      )}
      {waiting && (
        <div className="loop-point-actions">
          <button type="button" className="loop-btn primary" data-testid="loop-point-save"
            disabled={busy || offers.off('loopPointSave', loop.id) || text.situation.trim() === '' || text.action.trim() === ''} onClick={() => void send('loopPointSave')}>
            {t('loop.ui.point.save')}
          </button>
          <button type="button" className="loop-btn" data-testid="loop-point-edit" disabled={busy || offers.off('loopPointSave', loop.id)} onClick={() => setEdit(edit ? null : text)}>
            {t(edit ? 'loop.ui.point.cancelEdit' : 'loop.ui.point.edit')}
          </button>
          <button type="button" className="loop-btn danger" data-testid="loop-point-drop" disabled={busy || offers.off('loopPointDrop', loop.id)} onClick={() => void send('loopPointDrop')}>
            {t('loop.ui.point.drop')}
          </button>
          <span className="spacer" />
          {point?.agent && <span className="loop-iteration-meta">{t('loop.ui.point.foundBy', { agent: judgeName(point.agent) })}</span>}
        </div>
      )}
      {error && <div className="loop-detail-error" role="alert">{error}</div>}
      {used.length > 0 && (
        <details className="loop-points-block" data-testid="loop-points-used">
          <summary>{t('loop.ui.point.used', { count: used.length })}</summary>
          <ul className="loop-notes-list">
            {used.map((one) => <li key={one.id} className="loop-note-row"><p className="loop-note-text">{sanitizeDisplayText(one.text)}</p></li>)}
          </ul>
        </details>
      )}
      <SavedLoopPoints points={points} />
    </section>
  );
}
