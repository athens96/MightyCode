// MC-446 / MC-447: a bot's one-time requests in its own chat, above the composer: the draft the bot proposed (nothing is watched
// until 이대로 시작; 취소 or closing the window registers nothing) and the requests asked here that wait or just ended. The waiting
// card is the same on the bot home (BotHome.tsx). The host's bot_once.rs makes both and does what is asked.
import { useCallback, useEffect, useState } from 'react';
import { useServices } from '../app/context';
import { startVisibleInterval } from '../app/visibility';
import { escapeCssAttr } from '../app/cssEscape';
import {
  fieldTime, isOnceView, onceAnswered, onceAnswers, onceLines, onceOpen, onceStatusDots, onceStatusKeys,
  type OnceAnswers, type OnceDraftCard, type OnceView, type OnceWaitingCard,
} from './onceRequestRules';
import './reportBox.css';
import './onceRequest.css';

/** Scrolls the chat to the question `entry` once it is drawn. */
export function revealEntry(entry: string | null | undefined) {
  if (!entry || typeof document === 'undefined') return;
  document.querySelector<HTMLElement>(`[data-entry-id="${escapeCssAttr(entry)}"]`)?.scrollIntoView({ block: 'center' });
}

/** The draft's card: its sentence and facts, the questions still open, its warnings, 이대로 시작 / 고치기 / 취소. */
export function OnceDraftView({ card, busy, onStart, onFix, onCancel }: {
  card: OnceDraftCard;
  busy: boolean;
  onStart: (answers: OnceAnswers) => void;
  onFix: () => void;
  onCancel: () => void;
}) {
  const { t } = useServices();
  const [url, setUrl] = useState('');
  const [until, setUntil] = useState('');
  const [words, setWords] = useState('');
  const [anyNew, setAnyNew] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const form = { url, until, words, anyNew, confirm };
  // MC-446: nothing starts while the address is still being looked at; the host refuses it too.
  const ready = !card.blocked && !card.looking && onceAnswered(card, form);
  return (
    <article className="report-card once-card" data-testid="once-draft">
      <div className="report-card-head">
        <span className="tone-dot dot-wait" aria-hidden="true" />
        <b>{t('botOnce.title')}</b>
      </div>
      <p className="report-summary" data-testid="once-summary">{card.summary}</p>
      {card.facts.length > 0 && <ul className="once-facts" data-testid="once-facts">{card.facts.map((fact) => <li key={fact}>{fact}</li>)}</ul>}
      {card.gaps.map((gap) => (
        <div key={gap.kind} className="once-ask" data-testid="once-ask" data-kind={gap.kind}>
          <span>{gap.ask}</span>
          {gap.kind === 'url' && (
            <input type="url" className="once-input" value={url} placeholder="https://" aria-label={gap.ask} onChange={(event) => setUrl(event.target.value)} />
          )}
          {(gap.kind === 'until' || gap.kind === 'confirmUntil') && (
            <input type="datetime-local" className="once-input" aria-label={gap.ask}
              value={until || (gap.kind === 'confirmUntil' ? fieldTime(gap.proposed) : '')} onChange={(event) => setUntil(event.target.value)} />
          )}
          {gap.kind === 'confirmUntil' && (
            <label className="bot-home-switch"><input type="checkbox" checked={confirm} data-testid="once-confirm-until" onChange={(event) => setConfirm(event.target.checked)} />{t('botOnce.ask.yes')}</label>
          )}
          {gap.kind === 'condition' && (
            <>
              <input type="text" className="once-input" value={words} aria-label={gap.ask} disabled={anyNew} onChange={(event) => setWords(event.target.value)} />
              <label className="bot-home-switch"><input type="checkbox" checked={anyNew} onChange={(event) => setAnyNew(event.target.checked)} />{t('botOnce.ask.anyNew')}</label>
            </>
          )}
        </div>
      ))}
      {card.looking && <p className="bot-home-line" role="status">{t('botOnce.checking')}</p>}
      {card.warnings.map((warning) => <p key={warning} className="bot-home-line once-warning" data-testid="once-warning">{warning}</p>)}
      <div className="report-actions">
        <button type="button" className="btn primary" disabled={busy || !ready} data-testid="once-start" onClick={() => onStart(onceAnswers(card, form))}>{t('botOnce.start')}</button>
        <button type="button" className="btn" disabled={busy} data-testid="once-fix" onClick={onFix}>{t('botOnce.fix')}</button>
        <button type="button" className="btn" disabled={busy} data-testid="once-cancel" onClick={onCancel}>{t('botOnce.cancel')}</button>
      </div>
    </article>
  );
}

/** A waiting request's card: what it waits for, its looks or how it ended, its result's source, and 이 부탁만 취소. */
export function OnceWaitingView({ card, busy, onCancel, onOpenQuestion, onOpenUrl, now }: {
  card: OnceWaitingCard;
  busy: boolean;
  onCancel?: () => void;
  onOpenQuestion?: () => void;
  onOpenUrl: (url: string) => void;
  now?: Date;
}) {
  const { t } = useServices();
  const [asking, setAsking] = useState(false);
  const source = card.result?.url;
  return (
    <article className="report-card once-card" data-testid="once-waiting" data-status={card.status}>
      <div className="report-card-head">
        <span className={'tone-dot ' + onceStatusDots[card.status]} aria-hidden="true" />
        <b>{card.place}</b>
        <span className="spacer" />
        <span className="report-status" data-testid="once-status">{t(onceStatusKeys[card.status])}</span>
      </div>
      {onceLines(card, t, now).map((line) => <p key={line} className="bot-home-line">{line}</p>)}
      {card.question && <p className="bot-home-line once-question">{t('botOnce.wait.asked', { question: card.question })}</p>}
      {asking && onCancel && (
        <div className="report-actions" data-testid="once-cancel-confirm">
          <span className="bot-home-line">{t('botOnce.wait.cancelWhat')}</span>
          <span className="spacer" />
          <button type="button" className="btn primary" disabled={busy} data-testid="once-cancel-yes" onClick={() => { setAsking(false); onCancel(); }}>{t('botOnce.wait.cancel')}</button>
          <button type="button" className="btn" onClick={() => setAsking(false)}>{t('bot.dialog.cancel')}</button>
        </div>
      )}
      <div className="report-actions">
        {source && <button type="button" className="btn" title={source} data-testid="once-source" onClick={() => onOpenUrl(source)}>{t('botOnce.wait.source')}</button>}
        {onOpenQuestion && <button type="button" className="btn" data-testid="once-question" onClick={onOpenQuestion}>{t('botOnce.wait.question')}</button>}
        {onCancel && onceOpen(card) && !asking && (
          <button type="button" className="btn" disabled={busy} data-testid="once-cancel-wait" onClick={() => setAsking(true)}>{t('botOnce.wait.cancel')}</button>
        )}
      </div>
    </article>
  );
}

/** The requests of the bot chat `paneId`; read again when its conversation moves (`tick`), and while the address is looked at. */
export function OnceRequests({ paneId, tick }: { paneId: string; tick: string }) {
  const { bridge, t, store } = useServices();
  const [view, setView] = useState<OnceView | null>(null);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const load = useCallback(() => {
    void bridge.call<unknown>('botOnce', { paneId }).then((value) => setView(isOnceView(value) ? value : null), () => {});
  }, [bridge, paneId]);
  useEffect(load, [load, tick]);
  const looking = view?.drafts.some((d) => d.looking) ?? false;
  const open = (view?.drafts.length ?? 0) + (view?.waiting.length ?? 0) > 0;
  // While the address is opened, soon; while something waits, now and then (its next look).
  useEffect(() => (open ? startVisibleInterval(looking ? 2_000 : 60_000, load) : undefined), [open, looking, load]);
  if (!view || (!open && !note)) return null;
  const act = (method: string, args: Record<string, unknown>) => {
    setBusy(true);
    void bridge.call<{ ok?: boolean; error?: string; note?: string }>(method, { paneId, ...args })
      .then((answer) => setNote(answer?.error ?? answer?.note ?? null), () => setNote(t('botOnce.error.gone')))
      .finally(() => { setBusy(false); load(); });
  };
  return (
    <section className="once-requests" data-testid="once-requests">
      {note && <p className="report-box-note" role="status" data-testid="once-note">{note}</p>}
      {view.drafts.map((card) => (
        <OnceDraftView key={card.id} card={card} busy={busy}
          onStart={(answers) => act('botOnceStart', { id: card.id, ...answers })}
          onFix={() => store.dispatch({ kind: 'fill', paneId, text: t('botOnce.fix.prompt', { summary: card.summary }) })}
          onCancel={() => act('botOnceDismiss', { id: card.id })} />
      ))}
      {view.waiting.map((card) => (
        <OnceWaitingView key={card.key} card={card} busy={busy}
          onCancel={() => act('botOnceCancel', { key: card.key })}
          onOpenQuestion={card.entry ? () => revealEntry(card.entry) : undefined}
          onOpenUrl={(url) => { void bridge.call('openUrl', { url }).catch(() => {}); }} />
      ))}
    </section>
  );
}
