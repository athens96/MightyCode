import { memo, useCallback, useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { enterAction } from '../composer/keys';
import { isDictating, isReadingAloud, isReadingAloudIn, speakAnswer, stopReadAloud, subscribeReadAloud } from '../composer/readAloud';
import { isPushToTalkShortcut, resolveVoiceLanguage } from '../composer/voiceModel';
import { Icon } from '../icons/Icon';
import { isLanguage } from '../i18n/locale';
import { macHost } from '../shell/menu';
import { sameDestinations } from './assistantModel';
import { briefing, briefingOwner } from './briefing';
import { Core, type Phase } from './Core';
import { cancelJarvisCapture } from './mode';
import { MicGlyph, QuestionMic } from './QuestionMic';
import { conversation, makeQuestion, maxQuestion, readPreference, responders, setPreference, type Responder } from './questionModel';
import type { SystemSample } from './system';
import type { Store } from '../store/store';
import './questions.css';

interface Props {
  blocked?: boolean;
  sample?: SystemSample;
  running: number;
  waiting: number;
  delegate: (target?: string) => void;
}

export const Questions = memo(function Questions(props: Props) {
  const { store } = useServices();
  const options = useStoreSelector(responders, sameDestinations);
  const [selected, setSelected] = useState(readPreference);
  const choice = options.find(d => d.preference === selected);
  // When the chosen agent goes away (pane closed, model or sandbox changed), its unsent text moves to the
  // device thread so it stays on screen. It moves on only when the user picks an agent; nothing is sent.
  const shown = useRef(choice?.key);
  if (shown.current !== choice?.key) {
    if (shown.current && !choice) carryDraft(store, shown.current, '');
    shown.current = choice?.key;
  }
  function select(next: Responder | undefined) {
    // A provider choice can come after asking an unrecognised question locally, or after the saved one was lost.
    // Don't silently submit it or transfer any text from one AI destination to another.
    if (!choice && next) carryDraft(store, '', next.key);
    const value = next?.preference ?? '';
    setPreference(value);
    setSelected(value);
  }
  return <QuestionPane key={choice?.key ?? ''} {...props} choice={choice} options={options}
    lost={!!selected && !choice} select={select} />;
});

function carryDraft(store: Store, from: string, to: string) {
  const source = conversation(store, from);
  const target = conversation(store, to);
  if (!target.draft && source.draft) {
    target.draft = source.draft;
    source.draft = '';
  }
}

interface PaneProps extends Props {
  choice?: Responder;
  options: Responder[];
  lost: boolean;
  select: (next?: Responder) => void;
}

let captures = 0;
const mutedKey = 'mighty.jarvis.muted';

function isMuted() {
  try { return localStorage.getItem(mutedKey) === 'true'; }
  catch { return false; }
}

function QuestionPane({ blocked: overlay, sample, running, waiting, delegate, choice, lost, options, select }: PaneProps) {
  const services = useServices();
  const { store, t } = services;
  const thread = conversation(store, choice?.key ?? '');
  const [draft, setDraft] = useState(thread.draft);
  const [turns, setTurns] = useState(thread.exchanges);
  const [problem, setProblem] = useState('');
  const [field, setField] = useState('');
  const [capturePhase, setCapturePhase] = useState<Phase>('preparing');
  const [pending, setPending] = useState('');
  const current = useRef<ReturnType<typeof makeQuestion> | null>(null);
  const capture = useRef('');
  const editor = useRef<HTMLTextAreaElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const feed = useRef<HTMLDivElement>(null);
  const { enabled, voiceLanguage, dialog } = useStoreSelector(s => ({
    enabled: s.snapshot?.voiceEnabled !== false, voiceLanguage: s.snapshot?.voiceLanguage,
    dialog: !!s.shell?.dialogOpen || !!s.dialogs.length || !!s.natives.length || s.picture !== undefined,
  }), shallowEqual);
  const blocked = overlay || dialog;
  const appLanguage = document.documentElement.lang.split('-')[0] || 'ko';
  const language = isLanguage(appLanguage) ? appLanguage : 'ko';
  const uiTag = resolveVoiceLanguage(undefined, language);
  const inputTag = resolveVoiceLanguage(voiceLanguage, language);
  const inputLanguage = inputTag.split('-')[0]?.toLowerCase() || '';
  const [muted, setMuted] = useState(isMuted);
  const silent = useRef(muted);
  const micInfo = useId();
  const owner = 'jarvis:question:' + useId();
  const speaking = useSyncExternalStore(subscribeReadAloud, isReadingAloud, () => false);
  const dictating = useSyncExternalStore(subscribeReadAloud, isDictating, () => false);
  const ownSpeech = isReadingAloudIn(owner);
  const reporting = isReadingAloudIn(briefingOwner);
  const haveDialogue = turns.length > 0 || !!pending;
  const busy = !!field || !!pending;
  const micBusy = dictating || !!field;
  const canListen = enabled && !blocked && !pending && !micBusy;
  const speech = 'speechSynthesis' in window;
  const phase: Phase = field ? capturePhase : pending ? 'thinking' : speaking ? 'speaking' : problem ? 'attention' : 'idle';
  const heading = reporting ? t('jarvis.briefing.speaking') : phase === 'idle' && haveDialogue ? t('jarvis.ask.follow')
    : t('jarvis.phase.' + phase);
  const change = (text: string) => { thread.draft = text; setDraft(text); };

  function toggleSpokenReplies() {
    const next = !muted;
    silent.current = next;
    setMuted(next);
    if (next) stopReadAloud(owner);
    try { localStorage.setItem(mutedKey, String(next)); }
    catch { /* Keep the preference for this view. */ }
  }

  function read(text: string, source = owner, languageTag = uiTag) {
    const failed = () => setProblem(current => current || t('jarvis.briefing.error'));
    if (!speakAnswer(text, languageTag, source, failed)) failed();
  }

  const stop = useCallback(() => {
    capture.current = '';
    setField('');
    current.current?.cancel();
    current.current = null;
    setPending('');
    stopReadAloud(owner);
    stopReadAloud(briefingOwner);
  }, [owner]);

  const ask = async (raw: string, origin: 'typed' | 'voice' | 'quick') => {
    if (current.current || capture.current || blocked || document.hidden || !raw.trim()) return;
    const spoken = origin === 'voice' && isLanguage(inputLanguage);
    const query = makeQuestion(services, choice, thread.exchanges, raw, spoken ? inputLanguage : language, sample);
    setProblem('');
    stopReadAloud(owner);
    stopReadAloud(briefingOwner);
    current.current = query;
    setPending(query.question);
    const reply = await query.answer().catch(() => ({ error: 'failed' } as const));
    if (query !== current.current) return;
    current.current = null;
    setPending('');
    if (document.hidden) return;
    if ('error' in reply) {
      const message = t('jarvis.ask.error.' + (reply.error === 'choose' && !options.length ? (macHost() ? 'none' : 'macOnly') : reply.error));
      setProblem(message);
      if (origin === 'voice') {
        if (!thread.draft && raw.length <= maxQuestion) change(raw);
        if (!silent.current && speech) read(message);
      }
      return;
    }
    const spokenLanguage = query.topic === 'repeat' ? thread.exchanges.at(-1)?.spokenLanguage ?? uiTag
      : query.topic || !spoken ? uiTag : inputTag;
    const answer = { id: query.id, question: query.question, answer: reply.answer, local: reply.local, spokenLanguage };
    thread.exchanges = [...thread.exchanges.slice(-17), answer];
    setTurns(thread.exchanges);
    if (origin === 'typed' && thread.draft === raw) change('');
    if (origin === 'voice' && !silent.current && speech) read(answer.answer, owner, spokenLanguage);
  };

  const listen = useCallback(() => {
    if (capture.current || current.current || !enabled || blocked || document.hidden || isDictating()) return;
    stopReadAloud();
    setProblem('');
    setCapturePhase('preparing');
    capture.current = ':field:jarvis-question-' + (++captures);
    setField(capture.current);
  }, [enabled, blocked]);

  function captured(words: string, error?: string) {
    if (!field || capture.current !== field || blocked || !enabled) return;
    capture.current = '';
    setField('');
    if (error || !words || document.hidden) {
      setProblem(error || t('jarvis.ask.notHeard'));
      return;
    }
    void ask(words, 'voice');
  }

  useLayoutEffect(() => {
    if (!(!enabled && field) && !blocked) return;
    const interrupted = current.current;
    stop();
    // A dialog over the dashboard cancels the pending answer. Say so, and keep the question to send again.
    if (interrupted) {
      setProblem(t('jarvis.ask.error.cancelled'));
      if (!thread.draft && interrupted.question.length <= maxQuestion) change(interrupted.question);
    }
  }, [enabled, field, blocked, stop]);

  useEffect(() => {
    const hidden = () => { if (document.hidden) stop(); };
    const leaving = (event: Event) => {
      if (capture.current) { event.preventDefault(); stop(); }
    };
    const key = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || e.keyCode === 229 || e.repeat || blocked) return;
      if (e.key === 'Escape' && (capture.current || current.current || isReadingAloudIn(owner) || isReadingAloudIn(briefingOwner))) {
        e.preventDefault();
        stop();
      } else if (isPushToTalkShortcut(e, macHost()) && enabled) {
        e.preventDefault();
        if (capture.current) stop();
        else listen();
      }
    };
    document.addEventListener('visibilitychange', hidden);
    document.addEventListener('keydown', key);
    window.addEventListener(cancelJarvisCapture, leaving);
    return () => {
      document.removeEventListener('visibilitychange', hidden);
      document.removeEventListener('keydown', key);
      window.removeEventListener(cancelJarvisCapture, leaving);
    };
  }, [stop, listen, enabled, blocked, owner]);

  useLayoutEffect(() => () => {
    capture.current = '';
    current.current?.cancel();
    current.current = null;
    stopReadAloud(owner);
    stopReadAloud(briefingOwner);
  }, [owner]);

  useEffect(() => {
    // Put the start of a long answer in view. Never scroll the rest of the dashboard.
    const node = feed.current;
    if (node) node.scrollTop = Math.max(0, node.scrollHeight - (node.lastElementChild?.clientHeight ?? 0) - 12);
  }, [turns, pending]);

  function clear() {
    stop();
    setProblem('');
    thread.exchanges = [];
    setTurns([]);
    editor.current?.focus();
  }

  function playBriefing() {
    if (speaking) return stopReadAloud();
    setProblem('');
    read(briefing(t, new Date(), running, waiting, sample), briefingOwner);
  }

  const micText = t(field ? 'composer.voice.cancel' : pending ? 'jarvis.ask.cancel' : ownSpeech ? 'voice.readAloud.stop' : 'jarvis.ask.talk');
  const showStop = busy || ownSpeech;
  const shortcut = macHost() ? '⇧⌘M' : 'Ctrl+Shift+M';
  return <section className={'j-center j-questions' + (haveDialogue ? ' has-dialogue' : '')} aria-label={t('jarvis.ask.title')}>
    <div className="j-stage" ref={stage}>
      <Core phase={phase} />
      {(enabled || showStop) && <button type="button" className="j-talk" disabled={!showStop && !canListen}
        aria-label={micText} aria-describedby={showStop ? undefined : micInfo} title={micText + ' · ' + (showStop ? 'Esc' : shortcut)} data-testid="jarvis-talk"
        data-active={!!field} onClick={showStop ? stop : listen}>
        {showStop ? <Icon name="square" size={19} fill /> : <MicGlyph size={26} />}
      </button>}
    </div>
    <h1 role="status">{heading}</h1>
    {field && <QuestionMic field={field} stage={stage} setPhase={setCapturePhase} done={captured} />}
    {!field && !pending && <div className="j-intro" id={micInfo}>
      {enabled ? <>
        {!haveDialogue && <button type="button" className="j-talk-link" onClick={listen} disabled={!canListen}>
          {t('jarvis.ask.talk')} <kbd>{shortcut}</kbd></button>}
        {choice && <span>{t('jarvis.ask.auto')}</span>}
        {speech ? <button type="button" className="j-talk-link j-mute" aria-pressed={!muted} onClick={toggleSpokenReplies}
          aria-label={t('jarvis.ask.speechToggle')} data-testid="jarvis-mute">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
            <path d="M3 9h4l5-5v16l-5-5H3z" />
            <path d={muted ? 'M16 9l6 6m0-6-6 6' : 'M16 8a6 6 0 0 1 0 8M19 5a10 10 0 0 1 0 14'} />
          </svg>
          {t(muted ? 'jarvis.ask.muted' : 'jarvis.ask.spoken')}
        </button> : <span>{t('jarvis.ask.muted')}</span>}
      </> : !haveDialogue && <span>{t('jarvis.ask.voiceOff')}</span>}
    </div>}
    {haveDialogue && <div className="j-dialogue" ref={feed} role="log" aria-live="polite"
      aria-label={t('jarvis.ask.title')} tabIndex={0} data-testid="jarvis-transcript">
      {turns.map(turn => <article key={turn.id} className="j-exchange">
        <p className="j-you">{turn.question}</p>
        <div className="j-from">
          <Icon name={turn.local ? 'monitor' : 'sparkles'} size={13} />
          <span>{turn.local ? t('jarvis.ask.device') : choice?.label}</span>
          {speech && <button type="button" className="j-icon" title={t('jarvis.assistant.listen')}
            aria-label={t('jarvis.assistant.listen')} disabled={busy} onClick={() => read(turn.answer, owner, turn.spokenLanguage)}><Icon name="play" size={13} /></button>}
        </div>
        <p className="j-answer">{turn.answer}</p>
      </article>)}
      {pending && <article className="j-exchange"><p className="j-you">{pending}</p>
        <span className="j-waiting"><Icon name="loader-circle" />{t('jarvis.ask.answering')}</span></article>}
    </div>}
    {problem && <div className="j-ask-error" role="alert">{problem}</div>}
    <div className="j-prompts">
      {speech && <div className="j-brief">
        <button type="button" onClick={playBriefing} disabled={busy || dictating} aria-pressed={speaking}>
          <Icon name={speaking ? 'square' : 'play'} size={12} fill />
          {t(speaking ? 'voice.readAloud.stop' : 'jarvis.briefing.listen')}
        </button>
      </div>}
      {!haveDialogue && !field && <>
        <button type="button" className="j-small-action" onClick={() => void ask(t('jarvis.ask.qMedia'), 'quick')}>
          <Icon name="circle-pause" />{t('jarvis.ask.media')}
        </button>
        <button type="button" className="j-small-action" onClick={() => void ask(t('jarvis.ask.qNext'), 'quick')}>
          <Icon name="clock" />{t('jarvis.ask.schedule')}
        </button>
      </>}
      {!busy && turns.at(-1)?.local === 'media' && turns.at(-1)?.question !== t('jarvis.ask.qRemaining') &&
        <button type="button" className="j-small-action" onClick={() => void ask(t('jarvis.ask.qRemaining'), 'quick')}>
          <Icon name="clock" size={13} />{t('jarvis.ask.qRemaining')}
        </button>}
      {haveDialogue && <button type="button" className="j-small-action" disabled={busy} onClick={clear}>
        <Icon name="square-pen" size={13} />{t('jarvis.ask.clear')}
      </button>}
    </div>
    <div className="jarvis-assistant j-ask">
      <div className="jarvis-assistant-input">
        <textarea rows={2} ref={editor} value={draft} maxLength={maxQuestion} readOnly={busy}
          aria-label={t('jarvis.ask.placeholder')} placeholder={t('jarvis.ask.placeholder')}
          onChange={e => { change(e.target.value); setProblem(''); }}
          onKeyDown={e => {
            const action = enterAction(e.nativeEvent, macHost());
            if (action === 'pass') return;
            e.preventDefault();
            if (action !== 'swallow' && !busy) void ask(draft, 'typed');
          }} />
        <button type="button" className="jarvis-assistant-send" aria-label={t('jarvis.ask.send')}
          title={t('jarvis.ask.send')} disabled={busy || !draft.trim()} onClick={() => void ask(draft, 'typed')}>
          <Icon name="arrow-up" size={20} weight={2.3} />
        </button>
      </div>
      <div className="jarvis-assistant-controls">
        <label className="jarvis-assistant-target">
          <select value={choice?.target.paneId ?? ''} disabled={busy || !options.length}
            aria-label={t('jarvis.ask.target')} title={choice ? choice.label + ' · ' + choice.model : t('jarvis.ask.target')}
            onChange={e => select(options.find(d => d.target.paneId === e.target.value))}>
            <option value="">{t(lost ? 'jarvis.ask.lost' : options.length ? 'jarvis.ask.choose' : 'jarvis.ask.deviceOnly')}</option>
            {options.map(item => <option key={item.key} value={item.target.paneId}>{item.label}</option>)}
          </select>
          <Icon name="chevron-down" size={12} />
        </label>
        <button type="button" className="j-delegate" disabled={busy} onClick={() => delegate(choice?.target.paneId)}
          data-testid="jarvis-delegate"><Icon name="square-terminal" size={14} />{t('jarvis.ask.delegate')}</button>
      </div>
    </div>
  </section>;
}
