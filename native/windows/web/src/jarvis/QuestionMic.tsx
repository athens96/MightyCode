import { useEffect, useRef, useState, type RefObject } from 'react';
import { useServices } from '../app/context';
import { useComposerVoice } from '../composer/VoiceInput';
import { formatVoiceDuration } from '../composer/voiceModel';
import { Icon } from '../icons/Icon';
import { macHost } from '../shell/menu';
import type { Phase } from './Core';

export function MicGlyph({ size = 20 }: { size?: number }) {
  return <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" aria-hidden="true">
    <rect x="9" y="2" width="6" height="12" rx="3" />
    <path d="M5 10a7 7 0 0 0 14 0M12 17v5M9 22h6" />
  </svg>;
}

interface Props {
  field: string;
  stage: RefObject<HTMLDivElement | null>;
  setPhase: (phase: Phase) => void;
  done: (words: string, error?: string) => void;
}

// One mount per deliberate press. A fresh field id isolates a late recognition result from the next question.
export function QuestionMic({ field, stage, setPhase, done }: Props) {
  const { t } = useServices();
  const [started, setStarted] = useState(false);
  const [words, setWords] = useState('');
  const callback = useRef(done);
  callback.current = done;
  const voice = useComposerVoice({
    paneId: field, mac: macHost(), disabled: false, handsFree: true,
    onDictated: setWords, onAutoSend: setWords,
  });
  const { startVoice, stopVoice, phase, partial, permissionDenied, voiceError } = voice;
  useEffect(() => {
    let live = true;
    // Ignore Strict Mode's setup/cleanup pass. No recording is started by opening the dashboard.
    void Promise.resolve().then(async () => {
      if (!live) return;
      try { await startVoice(); }
      catch { if (live) callback.current('', t('composer.voice.errorFailed')); }
      if (live) setStarted(true);
    });
    return () => { live = false; };
  }, [startVoice, t]);

  useEffect(() => {
    setPhase(!started ? 'preparing' : phase === 'recording' ? 'listening' : 'transcribing');
    if (!started || phase !== 'idle') return;
    const error = permissionDenied ? t('composer.voice.permissionGuidance') : voiceError || undefined;
    callback.current(error ? '' : words.trim(), error);
  }, [started, phase, permissionDenied, voiceError, words, setPhase, t]);

  useEffect(() => {
    // A hard limit is a cancellation. Never send a truncated question or transcribe a silent room.
    const timer = setTimeout(() => callback.current('', t('jarvis.ask.error.timeout')),
      phase === 'transcribing' ? 25_000 : started ? 45_000 : 60_000);
    return () => clearTimeout(timer);
  }, [started, phase, t]);

  const recording = started && phase === 'recording';
  const level = recording ? voice.levels.at(-1) ?? 0 : 0;
  // Reuse the actual microphone meter without a second stream or re-rendering the conversation.
  useEffect(() => {
    const node = stage.current;
    node?.style.setProperty('--j-level', String(level));
    return () => { node?.style.removeProperty('--j-level'); };
  }, [stage, level]);
  return <div className="j-mic-capture">
    <div className="j-mic-live">
      {recording && <span className="j-mic-level" aria-hidden="true">
        {voice.levels.map((level, i) => <i key={i} style={{ height: Math.max(3, level * 28) }} />)}
      </span>}
      <span>{recording ? formatVoiceDuration(voice.seconds) : t(!started ? 'jarvis.phase.preparing' : 'composer.voice.transcribing')}</span>
      {recording && <button type="button" onClick={() => stopVoice(false)} className="j-small-action" data-testid="jarvis-finish-mic">
        <Icon name="check" size={15} />{t('composer.voice.done')}
      </button>}
    </div>
    {recording && <div className="j-mic-partial">{partial || t('jarvis.ask.silence')}</div>}
  </div>;
}
