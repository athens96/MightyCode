// MC-184: the bot memory panel (봇 메뉴 › 기억 관리…): a panel at the window's right edge with three tabs. 이 봇의 기억 lists the bot's
// notes and makes a tidy draft (duplicates merged), shown as a diff and applied only on the person's 적용; the host checks it again
// for secrets and refuses it when the notes changed since. USER.md is the person's notes for every bot (no bot writes it), with the
// switch for the silent save before a new conversation and at 80% context. 검색 searches every bot's notes and reports (the same
// index mighty-workspace's search_bot_memory reads).
import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useServices } from '../app/context';
import { Icon } from '../icons/Icon';
import { usePageOverlay } from './overlay';
import {
  botMemoryTabs, diffCounts, draftApplicable, hitKindKey, openBotMemoryEvent, snippetParts, userTooLong, utf8Bytes,
  type BotMemoryState, type BotMemoryTab, type MemoryHit, type TidyDraft,
} from './botMemoryRules';
import './botMemory.css';

const tabKeys: Record<BotMemoryTab, string> = {
  notes: 'bot.memory.tab.notes',
  user: 'bot.memory.tab.user',
  search: 'bot.memory.tab.search',
};

export interface BotMemoryActions {
  onTab: (tab: BotMemoryTab) => void;
  onMakeDraft: () => void;
  onApplyDraft: () => void;
  onDiscardDraft: () => void;
  onUserText: (text: string) => void;
  onSaveUser: () => void;
  onFlush: (on: boolean) => void;
  onQuery: (text: string) => void;
  onThisBot: (on: boolean) => void;
  onSearch: () => void;
  onClose: () => void;
}

export interface BotMemoryViewProps {
  state: BotMemoryState | null;
  tab: BotMemoryTab;
  draft: TidyDraft | null;
  userText: string;
  query: string;
  thisBot: boolean;
  hits: MemoryHit[] | null;
  note: string | null;
  busy: boolean;
  actions: BotMemoryActions;
}

/** The panel as drawn from what the host answered (pure, for the tests). */
export function BotMemoryView({ state, tab, draft, userText, query, thisBot, hits, note, busy, actions }: BotMemoryViewProps) {
  const { t } = useServices();
  const handle = state?.handle ? '@' + state.handle : '';
  const counts = draft ? diffCounts(draft.diff) : null;
  const tooLong = state ? userTooLong(userText, state.userMax) : false;
  return (
    <aside className="bot-memory" data-page-overlay="" data-testid="bot-memory" role="dialog" aria-label={t('bot.memory.title')}>
      <header className="bot-memory-head">
        <Icon name="brain-circuit" size={15} />
        <b>{t('bot.memory.title')}</b>
        {handle && <span className="bot-memory-handle">{handle}</span>}
        <span className="spacer" />
        <button type="button" className="icon-button" title={t('bot.dialog.cancel')} aria-label={t('bot.dialog.cancel')} onClick={actions.onClose}><Icon name="x" size={14} /></button>
      </header>
      <div className="bot-memory-tabs" role="tablist" aria-label={t('bot.memory.title')}>
        {botMemoryTabs.map((key) => (
          <button key={key} type="button" role="tab" aria-selected={tab === key} className={tab === key ? 'on' : ''} data-testid={'bot-memory-tab-' + key} onClick={() => actions.onTab(key)}>
            {t(tabKeys[key])}
            {key === 'notes' && state?.tidyOffered && <span className="tone-dot dot-wait" title={t('bot.memory.tidy.offered', { count: state.tidyAt })} aria-label={t('bot.memory.tidy.offered', { count: state.tidyAt })} />}
          </button>
        ))}
      </div>
      {note && <div className="bot-memory-note" role="status">{note}</div>}
      <div className="bot-memory-body">
        {state === null ? <p className="bot-wizard-muted">…</p> : tab === 'notes' ? (
          <section data-testid="bot-memory-notes">
            <div className="bot-memory-row">
              <span className="bot-memory-count">{t('bot.memory.count', { count: state.notes.length, max: state.maxNotes })}</span>
              <span className="spacer" />
              {!draft && <button type="button" className="btn" disabled={busy || state.notes.length === 0} data-testid="bot-memory-make-draft" onClick={actions.onMakeDraft}>{t('bot.memory.tidy.make')}</button>}
            </div>
            {state.tidyOffered && !draft && <p className="bot-memory-hint"><span className="tone-dot dot-wait" aria-hidden="true" /> {t('bot.memory.tidy.offered', { count: state.tidyAt })}</p>}
            {draft ? (
              <div className="bot-memory-card" data-testid="bot-memory-draft">
                <div className="bot-memory-card-head">
                  <b>{t('bot.memory.tidy.title')}</b>
                  <span className="spacer" />
                  <span className="bot-memory-count">{t('bot.memory.tidy.summary', { before: draft.before, after: draft.after })}</span>
                </div>
                {draft.secrets > 0 && <p className="bot-memory-warn" role="alert">{t('bot.memory.tidy.secret')}</p>}
                {counts && counts.removed + counts.added === 0
                  ? <p className="bot-wizard-muted">{t('bot.memory.tidy.nothing')}</p>
                  : (
                    <ul className="bot-memory-diff" aria-label={t('bot.memory.tidy.title')}>
                      {draft.diff.map((line, i) => (
                        <li key={i} className={'bot-memory-diff-line ' + line.kind} data-kind={line.kind}>
                          <span className="bot-memory-diff-mark" aria-hidden="true">{line.kind === 'removed' ? '−' : line.kind === 'added' ? '+' : ' '}</span>
                          <span>{line.text}</span>
                        </li>
                      ))}
                    </ul>
                  )}
                <p className="bot-memory-hint">{t('bot.memory.tidy.hint')}</p>
                <div className="bot-memory-actions">
                  <button type="button" className="btn" disabled={busy} onClick={actions.onDiscardDraft}>{t('bot.memory.tidy.discard')}</button>
                  <button type="button" className="btn primary" disabled={busy || !draftApplicable(draft)} data-testid="bot-memory-apply" onClick={actions.onApplyDraft}>{t('bot.memory.tidy.apply')}</button>
                </div>
              </div>
            ) : state.notes.length === 0 ? <p className="bot-wizard-muted">{t('bot.memory.empty')}</p> : (
              <ol className="bot-memory-list">
                {state.notes.map((line, i) => <li key={i}>{line}</li>)}
              </ol>
            )}
            <p className="bot-memory-hint">{t('bot.memory.notesHint')}</p>
          </section>
        ) : tab === 'user' ? (
          <section data-testid="bot-memory-user">
            <p className="bot-memory-hint">{t('bot.memory.user.hint')}</p>
            <textarea className="dialog-field bot-memory-textarea" value={userText} aria-label={t('bot.memory.tab.user')} placeholder={t('bot.memory.user.placeholder')}
              spellCheck={false} onChange={(e) => actions.onUserText(e.target.value)} />
            <div className="bot-memory-row">
              <span className={'bot-memory-count' + (tooLong ? ' over' : '')}>{t('bot.memory.user.bytes', { count: utf8Bytes(userText), max: state.userMax })}</span>
              <span className="spacer" />
              <button type="button" className="btn primary" disabled={busy || tooLong || userText === state.user} data-testid="bot-memory-save-user" onClick={actions.onSaveUser}>{t('bot.memory.user.save')}</button>
            </div>
            <label className="bot-memory-switch">
              <input type="checkbox" checked={state.flush} disabled={busy} onChange={(e) => actions.onFlush(e.target.checked)} />
              <span>
                <b>{t('bot.memory.flush')}</b>
                <span className="bot-memory-hint">{t('bot.memory.flushHint')}</span>
              </span>
            </label>
          </section>
        ) : (
          <section data-testid="bot-memory-search">
            <form className="bot-memory-row" onSubmit={(e) => { e.preventDefault(); actions.onSearch(); }}>
              <input className="dialog-field bot-memory-query" value={query} placeholder={t('bot.memory.search.placeholder')} aria-label={t('bot.memory.tab.search')}
                onChange={(e) => actions.onQuery(e.target.value)} />
              <button type="submit" className="btn" disabled={busy || query.trim() === ''}>{t('bot.memory.tab.search')}</button>
            </form>
            {handle && (
              <label className="bot-memory-check">
                <input type="checkbox" checked={thisBot} onChange={(e) => actions.onThisBot(e.target.checked)} /> {t('bot.memory.search.thisBot', { handle })}
              </label>
            )}
            {hits !== null && (hits.length === 0 ? <p className="bot-wizard-muted">{t('bot.memory.search.empty')}</p> : (
              <ul className="bot-memory-hits">
                {hits.map((hit, i) => (
                  <li key={i} className="bot-memory-card">
                    <div className="bot-memory-card-head">
                      <span className="bot-memory-kind">{t(hitKindKey(hit.kind))}</span>
                      <b>{hit.bot}</b>
                      <span className="spacer" />
                      {hit.at && <span className="bot-memory-count">{new Date(hit.at).toLocaleString()}</span>}
                    </div>
                    <p className="bot-memory-snippet">{snippetParts(hit.snippet).map((part, j) => part.found ? <mark key={j}>{part.text}</mark> : <span key={j}>{part.text}</span>)}</p>
                  </li>
                ))}
              </ul>
            ))}
            <p className="bot-memory-hint">{t('bot.memory.search.hint')}</p>
          </section>
        )}
      </div>
    </aside>
  );
}

/** Opens the panel for the bot in `openBotMemoryEvent`'s pane. */
export function BotMemoryHost() {
  const [pane, setPane] = useState<string | null>(null);
  useEffect(() => {
    const show = (event: Event) => setPane((event as CustomEvent<{ paneId?: string }>).detail?.paneId ?? null);
    window.addEventListener(openBotMemoryEvent, show);
    return () => window.removeEventListener(openBotMemoryEvent, show);
  }, []);
  return pane ? <BotMemoryPanel key={pane} pane={pane} onClose={() => setPane(null)} /> : null;
}

function BotMemoryPanel({ pane, onClose }: { pane: string; onClose: () => void }) {
  const { t, bridge } = useServices();
  usePageOverlay(true);
  const [state, setState] = useState<BotMemoryState | null>(null);
  const [tab, setTab] = useState<BotMemoryTab>('notes');
  const [draft, setDraft] = useState<TidyDraft | null>(null);
  const [userText, setUserText] = useState('');
  const [query, setQuery] = useState('');
  const [thisBot, setThisBot] = useState(false);
  const [hits, setHits] = useState<MemoryHit[] | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const load = useCallback(() => {
    void bridge.call<BotMemoryState>('botMemoryState', { paneId: pane }).then((value) => {
      setState(value);
      setUserText(value.user);
    }, () => setNote(t('bot.memory.search.failed')));
  }, [bridge, pane, t]);
  useEffect(load, [load]);
  // A draft made when the notes passed the line count is shown at once (still only applied on 적용).
  const makeDraft = useCallback(() => {
    setBusy(true);
    setNote(null);
    void bridge.call<TidyDraft>('botMemoryTidyDraft', { paneId: pane }).then(setDraft, () => {}).finally(() => setBusy(false));
  }, [bridge, pane]);
  const offeredShown = useRef(false);
  const offered = state?.tidyOffered ?? false;
  useEffect(() => {
    if (!offered || offeredShown.current) return;
    offeredShown.current = true;
    makeDraft();
  }, [offered, makeDraft]);
  const call = async <T,>(method: string, args: Record<string, unknown>): Promise<T | null> => {
    setBusy(true);
    try {
      return await bridge.call<T>(method, args);
    } catch {
      return null;
    } finally {
      setBusy(false);
    }
  };
  const actions: BotMemoryActions = {
    onTab: (next) => { setTab(next); setNote(null); },
    onMakeDraft: makeDraft,
    onDiscardDraft: () => setDraft(null),
    onApplyDraft: () => {
      if (!draft) return;
      void call<{ ok?: boolean; removed?: number; error?: string }>('botMemoryTidyApply', { paneId: pane, draft: draft.draft }).then((answer) => {
        setNote(answer?.ok ? t('bot.memory.tidy.applied', { count: answer.removed ?? 0 }) : answer?.error ?? t('bot.memory.search.failed'));
        setDraft(null);
        load();
      });
    },
    onUserText: setUserText,
    onSaveUser: () => {
      void call<{ ok?: boolean; error?: string }>('botUserNotesSave', { text: userText }).then((answer) => {
        setNote(answer?.ok ? t('bot.memory.user.saved') : answer?.error ?? t('bot.memory.user.notSaved'));
        if (answer?.ok) load();
      });
    },
    onFlush: (on) => {
      void call<{ flush: boolean }>('botMemoryFlushSet', { on }).then((answer) => {
        if (answer && state) setState({ ...state, flush: answer.flush });
      });
    },
    onQuery: setQuery,
    onThisBot: setThisBot,
    onSearch: () => {
      void call<{ hits: MemoryHit[]; error?: string }>('botMemorySearch', { query, bot: thisBot ? pane : undefined, limit: 20 }).then((answer) => {
        setHits(answer?.hits ?? []);
        setNote(answer?.error ?? null);
      });
    },
    onClose,
  };
  return createPortal(
    <BotMemoryView state={state} tab={tab} draft={draft} userText={userText} query={query} thisBot={thisBot} hits={hits} note={note} busy={busy} actions={actions} />,
    document.body,
  );
}
