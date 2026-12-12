import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import type { Translate } from '../i18n/locale';
import { useServices } from '../app/context';
import { attachmentRefusal, toBase64 } from '../composer/attachments';
import { usePageOverlay } from './overlay';
import type { SidebarBot } from './types';
import './quickBot.css';

const quickEvent = 'mighty:quick-bot';
interface Draft { paneId: string; files: File[]; text: string; immediate?: boolean }
export function openQuickBot(paneId: string, files: File[] = [], text = '', immediate = false) {
  window.dispatchEvent(new CustomEvent<Draft>(quickEvent, { detail: { paneId, files, text, immediate } }));
}

export function QuickBot({ bots }: { bots: readonly SidebarBot[] }) {
  const { bridge, t } = useServices();
  const [draft, setDraft] = useState<Draft | null>(null);
  usePageOverlay(draft !== null);
  const first = bots[0]?.id;
  useEffect(() => {
    const open = (e: Event) => {
      if (draft) return;
      setDraft((e as CustomEvent<Draft>).detail);
    };
    const key = (e: KeyboardEvent) => {
      if (first && !draft && !e.defaultPrevented && !e.repeat && (e.ctrlKey || e.metaKey) && e.shiftKey && e.code === 'KeyB'
          && !document.querySelector('[aria-modal="true"], dialog[open]')) {
        e.preventDefault();
        openQuickBot(first);
      }
    };
    window.addEventListener(quickEvent, open);
    window.addEventListener('keydown', key);
    return () => { window.removeEventListener(quickEvent, open); window.removeEventListener('keydown', key); };
  }, [first, draft]);
  return draft && <CaptureForm initial={draft} bots={bots} t={t} close={() => setDraft(null)}
    sendRequest={args => bridge.call<boolean>('botQuickSend', args)}
    shortcut={import.meta.env.MODE === 'tauri' && <ShortcutOption t={t}
      change={enabled => bridge.call<boolean>('botQuickShortcut', { enabled })} />} />;
}

export function ShortcutOption({ t, change }: { t: Translate; change: (enabled?: boolean) => Promise<boolean> }) {
  const [enabled, setEnabled] = useState(false);
  const [busy, setBusy] = useState(true);
  const [conflict, setConflict] = useState(false);
  useEffect(() => {
    void change().then(on => {
      setEnabled(on);
      setConflict(!on && localStorage.getItem('botQuickShortcut') === 'true');
    }).catch(() => setConflict(true)).finally(() => setBusy(false));
  }, []);
  async function toggle(next: boolean) {
    setBusy(true);
    try {
      const on = await change(next);
      setEnabled(on);
      setConflict(false);
      localStorage.setItem('botQuickShortcut', String(on));
    } catch { setConflict(true); }
    finally { setBusy(false); }
  }
  return <label>
    <input type="checkbox" checked={enabled} disabled={busy} onChange={e => void toggle(e.target.checked)} />
    {t('bot.quick.global')} · {navigator.platform.includes('Mac') ? '⌘' : 'Ctrl'}+Shift+B
    {conflict && <span role="alert">{t('bot.quick.conflict')}</span>}
  </label>;
}

type Bot = Pick<SidebarBot, 'id' | 'handle' | 'asleep'>;
export function CaptureForm({ initial, bots, t, close, sendRequest, shortcut }: {
  initial: Draft; bots: readonly Bot[]; t: Translate; close: () => void; shortcut?: React.ReactNode;
  sendRequest: (args: {paneId: string; text: string; files: {name: string; data: string}[]}) => Promise<boolean>;
}) {
  const [draft, setDraft] = useState(initial);
  const sending = useRef(false);
  const picker = useRef<HTMLInputElement>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (!dialog.current?.open) dialog.current?.showModal(); }, []);
  const bot = bots.find(b => b.id === draft.paneId);
  const refusal = attachmentRefusal(draft.files, 0, 0);
  const disabled = busy || !bot || bot.asleep || !!refusal || (!draft.text.trim() && !draft.files.length);
  const send = async () => {
    if (disabled || sending.current) return;
    sending.current = true;
    setBusy(true);
    setError('');
    try {
      const files = await Promise.all(draft.files.map(async file => ({ name: file.name, data: toBase64(await file.arrayBuffer()) })));
      if (await sendRequest({ paneId: draft.paneId, text: draft.text, files })) close();
      else setError(t('bot.quick.blocked'));
    } catch (reason) { setError(reason instanceof Error ? reason.message : t('bot.quick.blocked')); }
    finally { sending.current = false; setBusy(false); }
  };
  useEffect(() => { if (initial.immediate) void send(); }, []);
  const append = (files: FileList) => {
    const added = Array.from(files);
    setDraft(prev => ({ ...prev, files: prev.files.concat(added) }));
  };
  return createPortal(<dialog data-page-overlay="" ref={dialog} className="quick-bot" aria-label={t('bot.quick.title')}
    onCancel={e => { e.preventDefault(); if (!busy) close(); }}>
    <b>{t('bot.quick.title')}</b>
    {!bots.length && <p>{t('bot.sidebar.empty')}</p>}
    <select className="dialog-field" aria-label={t('bot.report.bot')} value={draft.paneId} disabled={busy}
      onChange={e => setDraft({ ...draft, paneId: e.target.value })}>
      {bots.map(b => <option key={b.id} value={b.id}>@{b.handle}</option>)}
    </select>
    <textarea onDragOver={e => e.preventDefault()} onDrop={e => {
      if (e.dataTransfer.files.length) { e.preventDefault(); if (!busy) append(e.dataTransfer.files); }
    }} className="dialog-field" autoFocus value={draft.text} disabled={busy} placeholder={t('bot.quick.placeholder')}
      onChange={e => setDraft({ ...draft, text: e.target.value })}
      onPaste={e => {
        if (e.clipboardData.files.length) {
          e.preventDefault();
          setDraft({ ...draft, files: draft.files.concat(Array.from(e.clipboardData.files)) });
        }
      }}
      onKeyDown={e => {
        if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); void send(); }
      }} />
    {draft.files.map((file, i) => <button className="btn" type="button" disabled={busy} key={i}
      onClick={() => setDraft({ ...draft, files: draft.files.filter((_, n) => n !== i) })}>{file.name} ×</button>)}
    {(error || refusal || bot?.asleep) && <p role="alert">{refusal ? t(refusal) : error || t('bot.sidebar.asleep')}</p>}
    {shortcut}
    <input hidden type="file" multiple ref={picker} onChange={e => {
      if (e.target.files) append(e.target.files);
      e.target.value = '';
    }} />
    <footer><button type="button" className="btn" disabled={busy} onClick={() => picker.current?.click()}>{t('composer.attach.name')}</button>
      <button type="button" className="btn" disabled={busy} onClick={close}>{t('common.cancel')}</button>
      <button className="btn primary" type="button" disabled={disabled} onClick={() => void send()}>{t('phone.composer.send')}</button></footer>
  </dialog>, document.body);
}
