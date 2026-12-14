import { memo, useEffect, useId, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { enterAction, maximumDraft } from '../composer/keys';
import { isDictating, isReadingAloudIn, speakAnswer, stopReadAloud, subscribeReadAloud } from '../composer/readAloud';
import type { ComposerState } from '../composer/types';
import { useComposerVoice, VoiceMicButton } from '../composer/VoiceInput';
import { formatVoiceDuration, insertDictatedText, resolveVoiceLanguage } from '../composer/voiceModel';
import { Icon } from '../icons/Icon';
import { hostCapabilities } from '../slot/host';
import { blockReason, destinations, draftsFor, lastAnswer, sameDestinations, type Destination } from './assistantModel';
import type { Phase } from './Core';
import { ComputerTasks } from './ComputerTasks';
import { canUseComputer, computerRequest } from './computerTask';
import './assistant.css';

interface Props {
  initialPane?: string;
  onOpenPane(id: string): void;
  onOpenCode(): void;
  onActivity(phase: Phase): void;
}

export const JarvisAssistant = memo(function JarvisAssistant(props: Props) {
  const { store } = useServices();
  const choices = useStoreSelector(destinations, sameDestinations);
  const drafts = draftsFor(store);
  const [selected, setSelected] = useState(() => {
    if (!props.initialPane && (drafts.read(drafts.last).text || drafts.read(drafts.last).task)) return drafts.last;
    const active = props.initialPane ?? store.getState().snapshot?.activeSessionId;
    return choices.find((d) => d.target.paneId === active)?.key ?? '';
  });
  // A first run assigns a conversation id. Follow that one transition only after the request
  // is accepted and its draft is clear. Never move any unsent text to a different conversation.
  const hasDraft = useSyncExternalStore(drafts.subscribe, () => !!(drafts.read(selected).text || drafts.read(selected).task), () => false);
  const choice = choices.find((d) => d.key === selected) ?? (selected && !hasDraft
    ? choices.find(({ target }) => target.resumeId && JSON.stringify({ ...target, resumeId: undefined }) === selected)
    : undefined);
  const key = choice?.key ?? selected;
  useEffect(() => { if (selected !== key) setSelected(key); }, [selected, key]);
  // A changed or closed destination must also cancel any recording bound to its field.
  return <AssistantField key={choice?.key ?? ''} {...props} choices={choices} choice={choice} selected={key} select={setSelected} />;
});

function AssistantField({ onOpenPane, onOpenCode, onActivity, choices, choice, selected, select }: Props & {
  choices: Destination[];
  choice?: Destination;
  selected: string;
  select(key: string): void;
}) {
  const { t, bridge, store } = useServices();
  const drafts = draftsFor(store);
  const readDraft = () => drafts.read(selected);
  const draft = useSyncExternalStore(drafts.subscribe, readDraft, readDraft);
  const id = choice?.target.paneId ?? '';
  const fieldId = id + ':field:jarvis-' + useId();
  const editor = useRef<HTMLTextAreaElement>(null);
  const mac = hostCapabilities()?.platform === 'macos';
  const [error, setError] = useState('');
  const { reason, composer, session, voiceEnabled, language, botsOff } = useStoreSelector((state) => {
    const snapshot = state.snapshot;
    const session = snapshot?.sessions.find((s) => s.id === id);
    return {
      session,
      reason: session ? blockReason(state, session) : null,
      composer: state.composers[id],
      voiceEnabled: snapshot?.voiceEnabled !== false,
      botsOff: snapshot?.botsEnabled === false && snapshot.sessions.some((pane) => pane.bot),
      language: resolveVoiceLanguage(snapshot?.voiceLanguage, typeof document === 'undefined' ? 'ko' : document.documentElement.lang),
    };
  }, shallowEqual);
  const options = useMemo(() => choices.map((dest) => <option key={dest.key} value={dest.target.paneId}>{dest.label}</option>), [choices]);
  const reply = useMemo(() => lastAnswer(session), [session]);
  const reading = useSyncExternalStore(subscribeReadAloud, () => isReadingAloudIn(fieldId) || isReadingAloudIn(id), () => false);

  // A pane that has never been visible may not yet have a composer in the page store.
  useEffect(() => {
    if (!id || composer) return;
    let live = true;
    void bridge.call<ComposerState>('composerState', { paneId: id }).then((state) => {
      if (!live || store.getState().composers[id]) return;
      if (state?.paneId === id) store.dispatch({ kind: 'composer', state });
      else setError('jarvis.assistant.blocked');
    }, () => { if (live) setError('jarvis.assistant.blocked'); });
    return () => { live = false; };
  }, [bridge, store, composer, id]);

  const voice = useComposerVoice({
    paneId: fieldId, mac, disabled: !voiceEnabled || !choice || draft.sending, handsFree: false,
    onDictated(words) {
      const field = editor.current;
      if (!field) return;
      const next = insertDictatedText(field.value, words, field.selectionStart, field.selectionEnd);
      drafts.edit(selected, next.text);
      requestAnimationFrame(() => {
        if (!field.isConnected) return;
        field.focus();
        field.setSelectionRange(next.cursor, next.cursor);
      });
    },
  });
  const microphone = useSyncExternalStore(subscribeReadAloud, isDictating, () => false);
  const preparing = microphone && voice.phase === 'idle';
  const listening = microphone || voice.phase !== 'idle';
  useEffect(() => {
    if (!voiceEnabled) voice.stopVoice(true);
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.isComposing && e.keyCode !== 229 && !e.defaultPrevented) voice.handleKeyDown(e);
    };
    document.addEventListener('keydown', key);
    return () => document.removeEventListener('keydown', key);
  }, [voice.handleKeyDown, voice.stopVoice, voiceEnabled]);

  const warning = (voice.permissionDenied && t('composer.voice.permissionGuidance')) || voice.voiceError
    || (error && t(error)) || (draft.failed && t('jarvis.assistant.failed'))
    || (!choice && selected && !draft.sending && t('jarvis.assistant.lost'))
    || (draft.text.trimStart().startsWith('/') && t('jarvis.assistant.slash'));
  const activity = preparing ? 'preparing' : listening ? 'listening' : reading ? 'speaking'
    : warning || reason === 'waiting' || reason === 'blocked' ? 'attention'
    : draft.sending || reason === 'working' ? 'thinking' : 'idle';
  useEffect(() => { onActivity(activity); }, [onActivity, activity]);
  useEffect(() => () => {
    stopReadAloud(fieldId);
    onActivity('idle');
  }, [fieldId, onActivity]);

  const notice = listening ? (voice.phase === 'recording'
    ? formatVoiceDuration(voice.seconds) + ' · ' + (voice.partial || t('composer.voice.listening'))
    : preparing ? '' : t('composer.voice.transcribing'))
    : warning || (draft.sending && t('graph.state.sending'))
      || (reason === 'preparing' ? t('composer.waitReady') : reason && t('jarvis.assistant.' + reason))
      || (session?.status === 'error' && t('jarvis.assistant.lastError'));
  const request = draft.task ? computerRequest(t, choice?.target, draft.task, draft.text, mac) : draft.text;
  const canSend = !!choice && !draft.sending && !listening && !reason && !!draft.text.trim()
    && !!request && request.length <= maximumDraft && !draft.text.trimStart().startsWith('/');
  function send() {
    if (!choice || !canSend || draft !== readDraft()) return;
    // A code editor still mounted behind the dashboard may be within its 300 ms draft write debounce.
    const codeDraft = [...document.querySelectorAll<HTMLTextAreaElement>('[data-testid="composer-input"]')]
      .some((field) => field.closest('[data-session-id]')?.getAttribute('data-session-id') === id && field.value);
    if (codeDraft) return setError('jarvis.assistant.draft');
    voice.stopVoice(true);
    stopReadAloud(fieldId);
    setError('');
    void drafts.send(selected, () => bridge.call<boolean>('jarvisSend', { target: choice.target, text: request }));
  }

  if (!choices.length && !draft.text && !draft.task) {
    return <section className="jarvis-assistant jarvis-assistant-empty">
      <span>{t(botsOff ? 'jarvis.assistant.botsOff' : 'jarvis.assistant.empty')}</span>
      <button type="button" onClick={onOpenCode}>{t('jarvis.assistant.code')} <Icon name="arrow-up-right" /></button>
    </section>;
  }

  return (
    <section className="jarvis-assistant" aria-label={t('jarvis.assistant.target')}>
      <div className="jarvis-assistant-response" data-warn={!!warning || activity === 'attention'}>
        <span role="status" aria-live="polite" className="jarvis-assistant-copy">{notice || (!listening && reply)}</span>
        {listening
          ? <button type="button" onClick={() => voice.stopVoice(true)}>{t('composer.voice.cancel')}</button>
          : reading
            ? <button type="button" onClick={() => stopReadAloud()}>{t('voice.readAloud.stop')}</button>
            : !notice && reply && typeof window !== 'undefined' && 'speechSynthesis' in window && <button type="button" aria-label={t('jarvis.assistant.listen')}
              title={t('jarvis.assistant.listen')} onClick={() => {
                if (!speakAnswer(reply, language, fieldId)) setError('jarvis.assistant.speechFailed');
              }}><Icon name="play" /></button>}
      </div>
      <ComputerTasks task={draft.task} mac={mac} available={canUseComputer(choice?.target)}
        disabled={listening || draft.sending} invalid={!!draft.task?.subject && !request}
        choose={(task) => { setError(''); drafts.chooseTask(selected, task); }} />
      <div className="jarvis-assistant-input">
        <textarea ref={editor} rows={2} value={draft.text} maxLength={maximumDraft} readOnly={draft.sending || !choice}
          aria-label={t('jarvis.assistant.placeholder')}
          placeholder={t(!choice ? 'jarvis.assistant.choose' : draft.task ? 'jarvis.computer.example.' + draft.task.scenario : 'jarvis.assistant.placeholder')}
          onChange={(e) => { setError(''); voice.dismissError(); voice.dismissPermission(); drafts.edit(selected, e.target.value); }}
          onKeyDown={(e) => {
            const key = e.nativeEvent;
            if (key.isComposing || key.keyCode === 229) return;
            if (voiceEnabled && voice.handleKeyDown(e)) return;
            const action = enterAction(key, mac);
            if (action === 'pass') return;
            e.preventDefault();
            if (action === 'send') send();
          }} />
        {voiceEnabled && <VoiceMicButton phase={voice.phase} mac={mac} disabled={!choice || draft.sending}
          className="jarvis-assistant-mic" testId="jarvis-mic" onPointerDown={voice.onMicPointerDown} onPointerUp={voice.onMicPointerUp} />}
        <button className="jarvis-assistant-send" type="button" title={t('composer.send.tooltip')} aria-label={t('composer.send.name')}
          disabled={!canSend} onClick={send}><Icon name="arrow-up" size={19} weight={2.4} /></button>
      </div>
      <div className="jarvis-assistant-controls">
        <label className="jarvis-assistant-target">
          <select aria-label={t('jarvis.assistant.target')} value={id} title={choice?.label}
            disabled={draft.sending || listening || !choices.length} onChange={(e) => {
              const destination = choices.find((d) => d.target.paneId === e.target.value);
              if (destination) select(destination.key);
            }}>
            {!choice && <option disabled value="">{t('jarvis.assistant.choose')}</option>}
            {options}
          </select>
          <Icon name="chevron-down" size={12} />
        </label>
        {composer?.pills && choice && <span className="jarvis-assistant-permission" data-elevated={choice.target.permissionMode !== 'manual'}
          title={composer.pills.permissionHelp}>
          <Icon name={composer.pills.unlocked ? 'lock-open' : 'shield'} size={12} />{composer.pills.permission}
          {choice.target.networkAccess && <span role="img" aria-label={t('settings.run.shellNetworkToggle')}
            title={t('tooltip.runSettings.network')}><Icon name="globe" size={12} /></span>}
        </span>}
        <button type="button" title={t(choice ? 'jarvis.assistant.open' : 'jarvis.assistant.code')}
          aria-label={t(choice ? 'jarvis.assistant.open' : 'jarvis.assistant.code')}
          onClick={() => choice ? onOpenPane(id) : onOpenCode()}><Icon name="square-arrow-out-up-right" size={15} /></button>
      </div>
    </section>
  );
}
