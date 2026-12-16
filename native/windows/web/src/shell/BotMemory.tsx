// MC-184: the bot memory panel (봇 메뉴 › 기억 관리…): a panel at the window's right edge with three tabs. 이 봇의 기억 lists the bot's
// notes and makes a tidy draft (duplicates merged), shown as a diff and applied only on the person's 적용; the host checks it again
// for secrets and refuses it when the notes changed since. USER.md is the person's notes for every bot (no bot writes it), with the
// switch for the silent save before a new conversation and at 80% context. 검색 searches every bot's notes and reports (the same
// index mighty-workspace's search_bot_memory reads). MC-186: 스킬 lists the skills (SKILL.md) this bot may use — the person's own in
// the app's data folder and the bot workspace repository's .mighty/skills — with what the static checks found; a repository's is used
// only once the person approves it as it is now (승인, by its hash), and a changed one asks again (bot_skills.rs).
// MC-448: 상단 고정 only orders the list; 새 대화에도 적용 chooses a note for every new conversation of this bot (asked once, with
// the room it takes, before it is saved). The preview card lists what the next new conversation is told, as the host tells it.
import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useServices } from '../app/context';
import { VoiceFieldMic } from '../composer/VoiceInput';
import { insertDictatedText } from '../composer/voiceModel';
import { Icon } from '../icons/Icon';
import { usePageOverlay } from './overlay';
import {
  applyCheck, botMemoryTabs, bytesOf, diffCounts, draftApplicable, hitKindKey, notSent, openBotMemoryEvent, snippetParts, userTooLong, utf8Bytes,
  type BotMemoryEditOp, type BotMemoryState, type BotMemoryTab, type MemoryHit, type TidyDraft,
} from './botMemoryRules';
import { blocked, findingKey, skillTone, skillToneDots, skillToneKeys, type SkillRow, type SkillsState } from './botSkillsRules';
import './botMemory.css';

const tabKeys: Record<BotMemoryTab, string> = {
  notes: 'bot.memory.tab.notes',
  user: 'bot.memory.tab.user',
  search: 'bot.memory.tab.search',
  skills: 'bot.skills.tab',
};

export interface BotMemoryActions {
  onTab: (tab: BotMemoryTab) => void;
  onMakeDraft: () => void;
  onEdit?: (op: BotMemoryEditOp, item: string, body?: string) => void;
  onApplyDraft: () => void;
  onDiscardDraft: () => void;
  onUserText: (text: string) => void;
  onSaveUser: () => void;
  onFlush: (on: boolean) => void;
  onSummaries: (on: boolean) => void;
  onQuery: (text: string) => void;
  onThisBot: (on: boolean) => void;
  onSearch: () => void;
  onClose: () => void;
  /** MC-186: 승인 / 승인 취소 of a repository skill. */
  onApproveSkill?: (row: SkillRow) => void;
  onRevokeSkill?: (row: SkillRow) => void;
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
  /** MC-186: `botSkillsState`'s answer (null while it comes). */
  skills?: SkillsState | null;
}

/** MC-448: what the next new conversation is told (the host's list), the chosen notes marked, with 모두 해제. */
export function SentPreview({ state, busy, onEdit }: { state: BotMemoryState; busy: boolean; onEdit?: BotMemoryActions['onEdit'] }) {
  const { t } = useServices();
  const sent = state.sent ?? [];
  const applied = new Set(state.applied ?? []);
  const left = notSent(state);
  return (
    <div className="bot-memory-card" data-testid="bot-memory-sent">
      <div className="bot-memory-card-head">
        <b>{t('bot.memory.sent.title')}</b>
        <span className="spacer" />
        <span className="bot-memory-count">{t('bot.memory.sent.count', { count: sent.length, bytes: bytesOf(state.applied ?? []), max: state.appliedMax ?? 3072 })}</span>
      </div>
      {sent.length === 0 ? <p className="bot-wizard-muted">{t('bot.memory.sent.empty')}</p> : (
        <ul className="bot-memory-sent">
          {sent.map((line, i) => (
            <li key={i} data-applied={applied.has(line) ? 'true' : 'false'}>
              <span className={'bot-memory-kind' + (applied.has(line) ? ' applied' : '')}>
                {applied.has(line) && <span className="tone-dot dot-done" aria-hidden="true" />}
                {t(applied.has(line) ? 'bot.memory.applied.badge' : 'bot.memory.sent.recent')}
              </span>
              <span>{line}</span>
            </li>
          ))}
        </ul>
      )}
      {left > 0 && <p className="bot-memory-hint">{t('bot.memory.sent.left', { count: left })}</p>}
      <p className="bot-memory-hint">{t('bot.memory.applied.hint')}</p>
      {applied.size > 0 && (
        <div className="bot-memory-actions">
          <button type="button" className="btn" disabled={busy} data-testid="bot-memory-clear-applied" onClick={() => onEdit?.('clearApplied', '')}>{t('bot.memory.applied.clear')}</button>
        </div>
      )}
    </div>
  );
}

/** MC-448: the question before a note is chosen: what it does, and (before anything is saved) when the chosen notes would not fit,
 * which of them could be shortened or let go. Choosing never lets another go by itself. */
export function ApplyConfirm({ state, note, busy, onEdit, onCancel }: {
  state: BotMemoryState; note: string; busy: boolean; onEdit?: BotMemoryActions['onEdit']; onCancel: () => void;
}) {
  const { t } = useServices();
  const check = applyCheck(state, note);
  return (
    <div className="bot-memory-card" data-testid="bot-memory-apply-confirm">
      <div className="bot-memory-card-head">
        <span className={'tone-dot ' + (check.fits ? 'dot-done' : 'dot-err')} aria-hidden="true" />
        <b>{t('bot.memory.apply')}</b>
        <span className="spacer" />
        <span className={'bot-memory-count' + (check.fits ? '' : ' over')}>{t('bot.memory.user.bytes', { count: check.bytes, max: check.max })}</span>
      </div>
      <p className="bot-memory-snippet">{t('bot.memory.apply.confirm', { note })}</p>
      {!check.fits && (
        <>
          <p className="bot-memory-warn" role="alert">{t('bot.memory.apply.over', { over: check.over, max: check.max })}</p>
          {check.trim.length > 0 && (
            <ul className="bot-memory-sent" data-testid="bot-memory-apply-trim">
              {check.trim.map(({ note: line, bytes }) => (
                <li key={line}>
                  <span className="bot-memory-kind">{t('bot.memory.apply.bytes', { bytes })}</span>
                  <span>{line}</span>
                  <button type="button" className="btn" disabled={busy} onClick={() => onEdit?.('unapply', line)}>{t('bot.memory.unapply')}</button>
                </li>
              ))}
            </ul>
          )}
        </>
      )}
      <div className="bot-memory-actions">
        <button type="button" className="btn" disabled={busy} onClick={onCancel}>{t('bot.dialog.cancel')}</button>
        <button type="button" className="btn primary" disabled={busy || !check.fits} data-testid="bot-memory-apply-note" onClick={() => onEdit?.('apply', note)}>{t('bot.memory.apply')}</button>
      </div>
    </div>
  );
}

/** The panel as drawn from what the host answered (pure, for the tests). */
export function BotMemoryView({ state, tab, draft, userText, query, thisBot, hits, note, busy, actions, skills = null }: BotMemoryViewProps) {
  const { t } = useServices();
  const [filter, setFilter] = useState('');
  const [fileError, setFileError] = useState(false);
  // MC-448: the note the person is about to choose for new conversations (asked before it is saved).
  const [choosing, setChoosing] = useState<string | null>(null);
  const edit: BotMemoryActions['onEdit'] = (op, item, body) => {
    if (op === 'apply' || op === 'delete' || (op === 'unapply' && item === choosing)) setChoosing(null);
    actions.onEdit?.(op, item, body);
  };
  const reference = async (file?: File) => {
    if (!file || busy) return;
    setFileError(false);
    try {
      if (file.size > 65536 || !/\.(txt|md)$/i.test(file.name)) return setFileError(true);
      const body = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer());
      actions.onEdit?.('add', file.name, body);
    } catch { setFileError(true); }
  };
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
        {tab === 'skills' ? (
          <section data-testid="bot-memory-skills">
            <p className="bot-memory-hint">{t('bot.skills.hint', { max: skills?.listMax ?? 20 })}</p>
            {skills === null ? <p className="bot-wizard-muted">…</p> : skills.skills.length === 0 ? <p className="bot-wizard-muted">{t('bot.skills.empty')}</p> : (
              <ul className="bot-memory-hits">
                {skills.skills.map((row) => {
                  const tone = skillTone(row);
                  return (
                    <li key={(row.repo ? 'repo:' : 'mine:') + row.slug} className="bot-memory-card" data-testid="bot-skill">
                      <div className="bot-memory-card-head">
                        <span className={'tone-dot ' + skillToneDots[tone]} aria-hidden="true" />
                        <b>{row.name || row.slug}</b>
                        <span className="bot-memory-kind">{t(row.repo ? 'bot.skills.from.repo' : 'bot.skills.from.mine')}</span>
                        <span className="spacer" />
                        <span className="bot-memory-count">{t(skillToneKeys[tone])}</span>
                      </div>
                      <p className="bot-memory-snippet"><code>@skill:{row.slug}</code>{row.summary ? ' — ' + row.summary : ''}</p>
                      {row.error && <p className="bot-memory-warn" role="alert">{row.error}</p>}
                      {row.findings.length > 0 && (
                        <ul className="bot-skill-findings">
                          {row.findings.map((f, i) => (
                            <li key={i}><span className={'tone-dot ' + (f.severity === 'block' ? 'dot-err' : 'dot-wait')} aria-hidden="true" /> {t(findingKey(f.kind))}: <code>{f.detail}</code></li>
                          ))}
                        </ul>
                      )}
                      {row.repo && !row.error && (
                        <div className="bot-memory-actions">
                          {row.approved
                            ? <button type="button" className="btn" disabled={busy} onClick={() => actions.onRevokeSkill?.(row)}>{t('bot.skills.revoke')}</button>
                            : <button type="button" className="btn primary" disabled={busy || blocked(row.findings)} data-testid="bot-skill-approve" onClick={() => actions.onApproveSkill?.(row)}>{t('bot.skills.approve')}</button>}
                        </div>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
            {skills && <p className="bot-memory-hint">{t('bot.skills.where', { mine: skills.globalDir, repo: skills.repoDir ?? '—' })}</p>}
            <p className="bot-memory-hint">{t('bot.skills.invokeHint')}</p>
          </section>
        ) : state === null ? <p className="bot-wizard-muted">…</p> : tab === 'notes' ? (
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
              <>
                {choosing !== null && state.notes.includes(choosing) && (
                  <ApplyConfirm state={state} note={choosing} busy={busy} onEdit={edit} onCancel={() => setChoosing(null)} />
                )}
                <SentPreview state={state} busy={busy} onEdit={edit} />
                <input type="search" className="dialog-field" aria-label={t('bot.memory.tab.search')} placeholder={t('bot.memory.tab.search')} value={filter} onChange={e => setFilter(e.target.value)} />
                <ol className="bot-memory-list">
                  {state.notes.filter(line => line.toLowerCase().includes(filter.toLowerCase()))
                    .sort((a, b) => Number(!!state.pinned?.includes(b)) - Number(!!state.pinned?.includes(a)))
                    .map((line, i) => {
                      const pinned = state.pinned?.includes(line);
                      const applied = state.applied?.includes(line);
                      return <li key={i} data-applied={applied ? 'true' : 'false'}>
                        {applied && <span className="bot-memory-kind applied" title={t('bot.memory.applied.badge')}><span className="tone-dot dot-done" aria-hidden="true" />{t('bot.memory.applied.badge')}</span>}
                        {line}
                        <button className="btn" type="button" disabled={busy} onClick={() => edit(pinned ? 'unpin' : 'pin', line)}>{t(pinned ? 'bot.memory.unpin' : 'bot.memory.pin')}</button>
                        {applied
                          ? <button className="btn" type="button" disabled={busy} data-testid="bot-memory-unapply" onClick={() => edit('unapply', line)}>{t('bot.memory.unapply')}</button>
                          : <button className="btn" type="button" disabled={busy} data-testid="bot-memory-choose" onClick={() => setChoosing(line)}>{t('bot.memory.apply')}</button>}
                        <button className="btn" type="button" disabled={busy} onClick={() => edit('delete', line)}>{t('phone.queue.remove')}</button>
                      </li>;
                    })}
                </ol>
              </>
            )}
            <p className="bot-memory-hint">{t('bot.memory.notesHint')}</p>
            <p className="bot-memory-hint" data-testid="bot-memory-effects">{t('bot.memory.applied.effects')}</p>
            <label className="bot-memory-hint" onDragOver={e => e.preventDefault()} onDrop={e => {
              e.preventDefault(); e.stopPropagation(); void reference(e.dataTransfer.files[0]);
            }}>
              {t('bot.memory.references')}
              <input type="file" accept=".txt,.md" disabled={busy} onChange={e => {
                void reference(e.target.files?.[0]); e.target.value = '';
              }} />
            </label>
            {fileError && <p role="alert">{t('files.preview.failed')}</p>}
            {!!state.references?.length && <p className="bot-memory-hint">{t('bot.memory.savedReferences')}</p>}
            {state.references?.map(name => <details key={name}>
              <summary>{name}</summary>
              <pre style={{ whiteSpace: 'pre-wrap', overflowWrap: 'anywhere', maxHeight: '16rem', overflowY: 'auto' }}>{state.referenceBodies?.[name]}</pre>
              <button type="button" className="btn" disabled={busy} onClick={() => edit('remove', name)}>{t('phone.queue.remove')}</button>
            </details>)}
          </section>
        ) : tab === 'user' ? (
          <section data-testid="bot-memory-user">
            <p className="bot-memory-hint">{t('bot.memory.user.hint')}</p>
            <textarea className="dialog-field bot-memory-textarea" value={userText} aria-label={t('bot.memory.tab.user')} placeholder={t('bot.memory.user.placeholder')}
              spellCheck={false} onChange={(e) => actions.onUserText(e.target.value)} />
            <div className="bot-memory-row">
              <span className={'bot-memory-count' + (tooLong ? ' over' : '')}>{t('bot.memory.user.bytes', { count: utf8Bytes(userText), max: state.userMax })}</span>
              <span className="spacer" />
              <VoiceFieldMic
                fieldId="bot-memory-user"
                disabled={busy}
                testId="bot-memory-user-mic"
                onDictated={(spoken) => actions.onUserText(insertDictatedText(userText, spoken).text)}
              />
              <button type="button" className="btn primary" disabled={busy || tooLong || userText === state.user} data-testid="bot-memory-save-user" onClick={actions.onSaveUser}>{t('bot.memory.user.save')}</button>
            </div>
            <label className="bot-memory-switch">
              <input type="checkbox" checked={!!state.summaries} disabled={busy} onChange={(e) => actions.onSummaries(e.target.checked)} />
              <span>
                <b>{t('bot.memory.kind.session')}</b>
                <span className="bot-memory-hint">{t('bot.memory.sessionHint')}</span>
              </span>
            </label>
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
              <VoiceFieldMic
                fieldId="bot-memory-search"
                disabled={busy}
                testId="bot-memory-search-mic"
                onDictated={(spoken) => actions.onQuery(insertDictatedText(query, spoken).text)}
              />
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
                      {hit.kind === 'session' && hit.workspaceId && hit.bot && (
                        <button type="button" className="btn" onClick={() => {
                          actions.onClose();
                          const draft = snippetParts(hit.snippet).map((part) => part.text).join('');
                          window.dispatchEvent(new CustomEvent('mighty:open-shared-memory', { detail: { workspaceId: hit.workspaceId, draft } }));
                        }}>{t('sharedMemory.open')}</button>
                      )}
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
  const [skills, setSkills] = useState<SkillsState | null>(null);
  const loadSkills = useCallback(() => {
    void bridge.call<SkillsState>('botSkillsState', { paneId: pane }).then(setSkills, () => setSkills({ skills: [], globalDir: '', listMax: 20 }));
  }, [bridge, pane]);
  useEffect(() => { if (tab === 'skills') loadSkills(); }, [tab, loadSkills]);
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
    onEdit: (op, item, body) => {
      void call<boolean>('botMemoryEdit', { paneId: pane, op, item, body }).then(ok => {
        setNote(ok ? null : t('files.preview.failed'));
        if (ok) void bridge.call<BotMemoryState>('botMemoryState', { paneId: pane }).then(setState, () => setNote(t('bot.memory.search.failed')));
      });
    },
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
    onSummaries: (on) => {
      void call<{ summaries: boolean }>('sessionSummariesSet', { on }).then((answer) => {
        if (answer) setState((prev) => prev && { ...prev, summaries: answer.summaries });
        setHits(null);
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
    onApproveSkill: (row) => {
      void call<{ ok?: boolean; error?: string }>('botSkillApprove', { paneId: pane, slug: row.slug, hash: row.hash }).then((answer) => {
        setNote(answer?.ok ? t('bot.skills.approved', { slug: row.slug }) : answer?.error ?? t('bot.skills.notSaved'));
        loadSkills();
      });
    },
    onRevokeSkill: (row) => {
      void call<{ ok?: boolean }>('botSkillRevoke', { paneId: pane, slug: row.slug }).then(() => {
        setNote(t('bot.skills.revoked', { slug: row.slug }));
        loadSkills();
      });
    },
  };
  return createPortal(
    <BotMemoryView state={state} tab={tab} draft={draft} userText={userText} query={query} thisBot={thisBot} hits={hits} note={note} busy={busy} actions={actions} skills={skills} />,
    document.body,
  );
}
