import { memo, useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react';
import { useServices } from '../app/context';
import { Icon } from '../icons/Icon';
import { listenPane } from '../panes/channel';
import { hostCapabilities } from '../slot/host';
import { setDictating } from './readAloud';
import {
  HANDS_FREE_SILENCE_MS,
  HANDS_FREE_SPEECH_LEVEL,
  WAVEFORM_BAR_COUNT,
  applyWorkspaceCodeHints,
  createVoiceController,
  formatVoiceDuration,
  hasWebSpeechFailedForSession,
  isPushToTalkShortcut,
  isWebSpeechSessionFatalError,
  markWebSpeechFailedForSession,
  normalizeWaveformBars,
  parseLanguagePackMissingError,
  resolveVoiceLanguage,
  type VoiceController,
  type VoicePhase,
  type VoiceStartResult,
} from './voiceModel';

export type { VoicePhase };

interface VoiceStatusResponse {
  nativeAvailable: boolean;
  engine: string;
  permission: string;
  onDevice?: boolean;
}

interface BrowserSpeechRecognitionInstance {
  lang: string;
  continuous: boolean;
  interimResults: boolean;
  onresult: ((event: { resultIndex: number; results: ArrayLike<{ isFinal: boolean; 0: { transcript: string } }> }) => void) | null;
  onerror: ((event: { error: string }) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
  abort(): void;
}

type BrowserSpeechRecognitionCtor = new () => BrowserSpeechRecognitionInstance;

function webSpeechConstructor(): BrowserSpeechRecognitionCtor | null {
  if (typeof window === 'undefined') return null;
  const win = window as unknown as {
    SpeechRecognition?: BrowserSpeechRecognitionCtor;
    webkitSpeechRecognition?: BrowserSpeechRecognitionCtor;
  };
  return win.SpeechRecognition ?? win.webkitSpeechRecognition ?? null;
}

function activeAppLanguage(preference: string | undefined): string {
  if (preference && preference !== 'system') return preference;
  if (typeof document !== 'undefined' && document.documentElement.lang) return document.documentElement.lang;
  if (typeof navigator !== 'undefined' && navigator.language) return navigator.language;
  return 'ko';
}

export function useComposerVoice({
  paneId,
  mac,
  disabled,
  handsFree = false,
  onDictated,
  onAutoSend,
}: {
  paneId: string;
  mac: boolean;
  disabled: boolean;
  /** MC-292: auto-stop & send after ~1.5 s of silence; Esc cancels. */
  handsFree?: boolean;
  onDictated: (text: string) => void;
  onAutoSend?: (text: string) => void;
}) {
  const { bridge, store, t } = useServices();
  const [phase, setPhase] = useState<VoicePhase>('idle');
  const [levels, setLevels] = useState<number[]>(() => normalizeWaveformBars([], WAVEFORM_BAR_COUNT));
  const [partial, setPartial] = useState('');
  const [seconds, setSeconds] = useState(0);
  const [permissionDenied, setPermissionDenied] = useState(false);
  const [voiceError, setVoiceError] = useState<string | null>(null);
  const [winHHint, setWinHHint] = useState(false);

  const phaseRef = useRef<VoicePhase>('idle');
  phaseRef.current = phase;
  const webRecRef = useRef<BrowserSpeechRecognitionInstance | null>(null);
  const webFinalRef = useRef('');
  const webCancelledRef = useRef(false);
  const webAudioCleanupRef = useRef<(() => void) | null>(null);
  const holdStartRef = useRef<number | null>(null);
  const keyHoldActiveRef = useRef(false);
  const activePaneIdRef = useRef<string | null>(null);
  const onDictatedRef = useRef(onDictated);
  onDictatedRef.current = onDictated;
  const onAutoSendRef = useRef(onAutoSend);
  onAutoSendRef.current = onAutoSend;
  const handsFreeRef = useRef(handsFree);
  handsFreeRef.current = handsFree;
  const handsFreeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const handsFreeHasSpeechRef = useRef(false);
  const autoSendPendingRef = useRef(false);
  const controllerRef = useRef<VoiceController | null>(null);

  const clearHandsFreeTimer = useCallback(() => {
    if (handsFreeTimerRef.current !== null) {
      clearTimeout(handsFreeTimerRef.current);
      handsFreeTimerRef.current = null;
    }
  }, []);

  const resetVisuals = useCallback(() => {
    clearHandsFreeTimer();
    handsFreeHasSpeechRef.current = false;
    setLevels(normalizeWaveformBars([], WAVEFORM_BAR_COUNT));
    setPartial('');
    setSeconds(0);
  }, [clearHandsFreeTimer]);

  const stopWebAudioMeter = useCallback(() => {
    if (webAudioCleanupRef.current) {
      webAudioCleanupRef.current();
      webAudioCleanupRef.current = null;
    }
  }, []);

  const scheduleHandsFreeSilence = useCallback(() => {
    if (!handsFreeRef.current || phaseRef.current !== 'recording') return;
    handsFreeHasSpeechRef.current = true;
    clearHandsFreeTimer();
    handsFreeTimerRef.current = setTimeout(() => {
      handsFreeTimerRef.current = null;
      if (phaseRef.current !== 'recording' || !handsFreeRef.current || !handsFreeHasSpeechRef.current) return;
      autoSendPendingRef.current = true;
      controllerRef.current?.stopVoice(false);
    }, HANDS_FREE_SILENCE_MS);
  }, [clearHandsFreeTimer]);

  const pushLevel = useCallback((level: number) => {
    setLevels((prev) => normalizeWaveformBars([...prev.slice(-(WAVEFORM_BAR_COUNT - 1)), level], WAVEFORM_BAR_COUNT));
    if (handsFreeRef.current && phaseRef.current === 'recording' && level >= HANDS_FREE_SPEECH_LEVEL) {
      scheduleHandsFreeSilence();
    }
  }, [scheduleHandsFreeSilence]);

  const deliverTranscript = useCallback((text: string) => {
    const shouldAutoSend = autoSendPendingRef.current;
    autoSendPendingRef.current = false;
    if (shouldAutoSend && onAutoSendRef.current) {
      onAutoSendRef.current(text);
    } else {
      onDictatedRef.current(text);
    }
  }, []);

  const formatNativeError = useCallback((rawMessage?: string): string => {
    const missingLang = parseLanguagePackMissingError(rawMessage);
    if (missingLang) {
      if (!mac) setWinHHint(true);
      return t('composer.voice.windowsLanguagePackMissing', { lang: missingLang });
    }
    return rawMessage ?? t('composer.voice.errorFailed');
  }, [mac, t]);

  const startWebSpeech = useCallback(async (bcp47: string, hints: string[]) => {
    // An explicit local recognizer is a privacy choice. A failed start must not send audio to Web Speech.
    const engine = store?.getState().snapshot?.voiceEngine;
    if (engine === 'whisper' || (mac && engine === 'native')) {
      setVoiceError(t(engine === 'whisper' ? 'settings.voice.activeWhisperMissing' : 'composer.voice.unavailable'));
      return false;
    }
    const Ctor = webSpeechConstructor();
    if (!Ctor || (!mac && hasWebSpeechFailedForSession())) {
      if (!mac) {
        markWebSpeechFailedForSession();
        setWinHHint(true);
        setVoiceError(t('composer.voice.windowsWinHHint'));
      } else {
        setVoiceError(t('composer.voice.unavailable'));
      }
      return false;
    }
    webCancelledRef.current = false;
    webFinalRef.current = '';
    const rec = new Ctor();
    rec.lang = bcp47;
    rec.continuous = true;
    rec.interimResults = true;
    rec.onresult = (event) => {
      let interim = '';
      for (let i = event.resultIndex; i < event.results.length; i++) {
        const item = event.results[i];
        if (!item) continue;
        const transcript = item[0]?.transcript ?? '';
        if (item.isFinal) webFinalRef.current += ' ' + transcript;
        else interim += transcript;
      }
      const preview = applyWorkspaceCodeHints((webFinalRef.current + ' ' + interim).trim(), hints, t('composer.voice.spokenDot'));
      setPartial(preview);
      if (preview.length > 0 && handsFreeRef.current) {
        scheduleHandsFreeSilence();
      }
    };
    rec.onerror = (event) => {
      stopWebAudioMeter();
      clearHandsFreeTimer();
      autoSendPendingRef.current = false;
      webRecRef.current = null;
      controllerRef.current?.onWebEnded();
      if (!mac && isWebSpeechSessionFatalError(event.error)) {
        markWebSpeechFailedForSession();
        setWinHHint(true);
        if (event.error === 'not-allowed' || event.error === 'service-not-allowed') {
          setPermissionDenied(true);
        }
        setVoiceError(t('composer.voice.windowsWinHHint'));
      } else if (event.error === 'not-allowed' || event.error === 'service-not-allowed') {
        setPermissionDenied(true);
      } else if (event.error !== 'aborted' && event.error !== 'no-speech') {
        setVoiceError(t('composer.voice.errorFailed'));
      }
    };
    rec.onend = () => {
      stopWebAudioMeter();
      clearHandsFreeTimer();
      webRecRef.current = null;
      if (webCancelledRef.current) {
        autoSendPendingRef.current = false;
        controllerRef.current?.onWebEnded();
        return;
      }
      const corrected = applyWorkspaceCodeHints(webFinalRef.current, hints, t('composer.voice.spokenDot'));
      controllerRef.current?.onWebEnded();
      if (corrected.length > 0) deliverTranscript(corrected);
      else autoSendPendingRef.current = false;
    };

    try {
      rec.start();
    } catch {
      if (!mac) {
        markWebSpeechFailedForSession();
        setWinHHint(true);
        setVoiceError(t('composer.voice.windowsWinHHint'));
      } else {
        setVoiceError(t('composer.voice.errorFailed'));
      }
      return false;
    }
    webRecRef.current = rec;

    // Optional live WebAudio microphone level meter for the waveform bars.
    if (typeof navigator !== 'undefined' && navigator.mediaDevices?.getUserMedia) {
      navigator.mediaDevices.getUserMedia({ audio: true }).then((stream) => {
        if (phaseRef.current !== 'recording' || webCancelledRef.current) {
          stream.getTracks().forEach((tr) => tr.stop());
          return;
        }
        const AudioCtx = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
        if (!AudioCtx) {
          stream.getTracks().forEach((tr) => tr.stop());
          return;
        }
        const ctx = new AudioCtx();
        const source = ctx.createMediaStreamSource(stream);
        const analyser = ctx.createAnalyser();
        analyser.fftSize = 256;
        source.connect(analyser);
        const buffer = new Uint8Array(analyser.frequencyBinCount);
        const timer = setInterval(() => {
          analyser.getByteTimeDomainData(buffer);
          let sum = 0;
          for (let i = 0; i < buffer.length; i++) {
            const norm = ((buffer[i] ?? 128) - 128) / 128;
            sum += norm * norm;
          }
          const rms = Math.sqrt(sum / buffer.length);
          pushLevel(Math.min(1, Math.max(0.14, rms * 4.2)));
        }, 70);
        webAudioCleanupRef.current = () => {
          clearInterval(timer);
          stream.getTracks().forEach((tr) => tr.stop());
          void ctx.close().catch(() => {});
        };
      }, () => {
        // Permission error is reported by SpeechRecognition.onerror.
      });
    }
    return true;
  }, [clearHandsFreeTimer, deliverTranscript, mac, pushLevel, scheduleHandsFreeSilence, stopWebAudioMeter, store, t]);

  const stopWebSpeech = useCallback((cancel: boolean) => {
    stopWebAudioMeter();
    clearHandsFreeTimer();
    if (cancel) autoSendPendingRef.current = false;
    const rec = webRecRef.current;
    if (!rec) return;
    if (cancel) {
      webCancelledRef.current = true;
      webRecRef.current = null;
      try { rec.abort(); } catch { /* ignore */ }
    } else {
      try { rec.stop(); } catch {
        controllerRef.current?.onWebEnded();
      }
    }
  }, [clearHandsFreeTimer, stopWebAudioMeter]);

  const envRef = useRef({
    paneId,
    bridge,
    store,
    t,
    disabled,
    startWebSpeech,
    stopWebSpeech,
    resetVisuals,
    pushLevel,
    deliverTranscript,
    formatNativeError,
    scheduleHandsFreeSilence,
  });
  envRef.current = {
    paneId,
    bridge,
    store,
    t,
    disabled,
    startWebSpeech,
    stopWebSpeech,
    resetVisuals,
    pushLevel,
    deliverTranscript,
    formatNativeError,
    scheduleHandsFreeSilence,
  };

  if (!controllerRef.current) {
    controllerRef.current = createVoiceController({
      getDisabled: () => envRef.current.disabled,
      getLanguage: () => {
        const snap = envRef.current.store?.getState().snapshot;
        return resolveVoiceLanguage(snap?.voiceLanguage, activeAppLanguage(snap?.languagePreference));
      },
      fetchHints: async () => {
        const reply = await envRef.current.bridge.call<{ hints?: string[] }>('voiceHints', { paneId: envRef.current.paneId });
        return reply?.hints;
      },
      fetchNativeAvailable: async () => {
        const status = await envRef.current.bridge.call<VoiceStatusResponse>('voiceStatus');
        return Boolean(status?.nativeAvailable);
      },
      startNative: async (language, hints) => {
        const targetPaneId = envRef.current.paneId;
        activePaneIdRef.current = targetPaneId;
        const res = await envRef.current.bridge.call<VoiceStartResult>('voiceStart', { paneId: targetPaneId, language, hints });
        return res ?? { started: false };
      },
      stopNative: async (cancel) => {
        if (cancel) autoSendPendingRef.current = false;
        const targetPaneId = activePaneIdRef.current ?? envRef.current.paneId;
        await envRef.current.bridge.call('voiceStop', { paneId: targetPaneId, cancel });
      },
      startWeb: (language, hints) => envRef.current.startWebSpeech(language, hints),
      stopWeb: (cancel) => envRef.current.stopWebSpeech(cancel),
      onPhaseChange: (next) => {
        phaseRef.current = next;
        if (next === 'idle' && !controllerRef.current?.isStarting()) setDictating(controllerRef, false);
        setPhase(next);
      },
      onResetVisuals: () => envRef.current.resetVisuals(),
      onClearErrors: () => {
        setPermissionDenied(false);
        setVoiceError(null);
      },
      onPermissionDenied: () => {
        autoSendPendingRef.current = false;
        setPermissionDenied(true);
      },
      onError: (msg) => {
        autoSendPendingRef.current = false;
        setVoiceError(envRef.current.formatNativeError(msg));
      },
      onLevel: (level) => envRef.current.pushLevel(level),
      onPartial: (next) => {
        setPartial(next);
        if (next.length > 0 && handsFreeRef.current) {
          envRef.current.scheduleHandsFreeSilence();
        }
      },
      onDictated: (text) => envRef.current.deliverTranscript(text),
    });
  }

  // Listen to native `voice` pushes from `src-tauri/src/voice.rs`.
  useEffect(() => listenPane('voice', paneId, (msg) => {
    controllerRef.current?.handleNativeEvent(msg);
  }), [paneId]);

  // Recording elapsed-seconds clock.
  useEffect(() => {
    if (phase !== 'recording') return undefined;
    setSeconds(0);
    const interval = setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => clearInterval(interval);
  }, [phase]);

  // Cleanup any live session if the pane changes or unmounts.
  useEffect(() => () => {
    clearHandsFreeTimer();
    autoSendPendingRef.current = false;
    controllerRef.current?.dispose();
    setDictating(controllerRef, false);
  }, [clearHandsFreeTimer, paneId]);

  const startVoice = useCallback(async () => {
    const voice = controllerRef.current;
    if (!voice || envRef.current.disabled || voice.isStarting() || voice.getPhase() !== 'idle') return;
    setDictating(controllerRef, true);
    autoSendPendingRef.current = false;
    try {
      await voice.startVoice();
    } finally {
      // Hints, engine availability and permission can resolve without entering the recording phase.
      if (!voice.isStarting() && voice.getPhase() === 'idle') setDictating(controllerRef, false);
    }
  }, []);
  const stopVoice = useCallback((cancel = false) => {
    clearHandsFreeTimer();
    if (cancel) autoSendPendingRef.current = false;
    controllerRef.current?.stopVoice(cancel);
  }, [clearHandsFreeTimer]);

  const openPermissionSettings = useCallback(() => {
    void bridge.call('voiceOpenSettings').catch(() => {});
  }, [bridge]);

  // Global Push-to-Talk shortcut (`⇧⌘M` on Mac / `Ctrl+Shift+M` on Windows) while this composer's pane is mounted & focused.
  const handleKeyDown = useCallback((event: {
    key: string;
    code?: string;
    metaKey: boolean;
    ctrlKey: boolean;
    shiftKey: boolean;
    altKey: boolean;
    repeat: boolean;
    preventDefault(): void;
  }): boolean => {
    const ctrl = controllerRef.current;
    if (event.key === 'Escape' && (phaseRef.current !== 'idle' || ctrl?.isStarting())) {
      event.preventDefault();
      stopVoice(true);
      return true;
    }
    if (!isPushToTalkShortcut(event, mac)) return false;
    event.preventDefault();
    if (event.repeat) return true;
    if (phaseRef.current === 'idle' && !ctrl?.isStarting()) {
      keyHoldActiveRef.current = true;
      holdStartRef.current = Date.now();
      void startVoice();
    } else if (phaseRef.current === 'recording' || ctrl?.isStarting()) {
      stopVoice(false);
    }
    return true;
  }, [mac, startVoice, stopVoice]);

  useEffect(() => {
    const onWindowKeyUp = (event: globalThis.KeyboardEvent) => {
      if (!keyHoldActiveRef.current) return;
      const releasedTrigger = event.key.toLowerCase() === 'm' || event.code === 'KeyM' || (!event.metaKey && !event.ctrlKey);
      if (!releasedTrigger) return;
      keyHoldActiveRef.current = false;
      const heldMs = Date.now() - (holdStartRef.current ?? Date.now());
      holdStartRef.current = null;
      // Hold >= threshold acts as Push-to-Talk (release to transcribe); a quick tap toggles dictation.
      controllerRef.current?.releasePushToTalk(heldMs);
    };
    window.addEventListener('keyup', onWindowKeyUp);
    return () => window.removeEventListener('keyup', onWindowKeyUp);
  }, []);

  const onMicPointerDown = useCallback(() => {
    if (disabled) return;
    const ctrl = controllerRef.current;
    if (phaseRef.current === 'idle' && !ctrl?.isStarting()) {
      holdStartRef.current = Date.now();
      void startVoice();
    } else if (phaseRef.current === 'recording' || ctrl?.isStarting()) {
      holdStartRef.current = null;
      stopVoice(false);
    } else if (phaseRef.current === 'transcribing') {
      holdStartRef.current = null;
      stopVoice(true);
    }
  }, [disabled, startVoice, stopVoice]);

  const onMicPointerUp = useCallback(() => {
    if (holdStartRef.current === null) return;
    const heldMs = Date.now() - holdStartRef.current;
    holdStartRef.current = null;
    controllerRef.current?.releasePushToTalk(heldMs);
  }, []);

  return {
    phase,
    levels,
    partial,
    seconds,
    permissionDenied,
    voiceError,
    winHHint,
    dismissPermission: () => setPermissionDenied(false),
    dismissError: () => {
      setVoiceError(null);
      setWinHHint(false);
    },
    openPermissionSettings,
    startVoice,
    stopVoice,
    handleKeyDown,
    onMicPointerDown,
    onMicPointerUp,
  };
}

export const VoiceMicButton = memo(function VoiceMicButton({
  phase,
  mac,
  disabled,
  compact = false,
  testId = 'composer-mic',
  className,
  onPointerDown,
  onPointerUp,
}: {
  phase: VoicePhase;
  mac: boolean;
  disabled?: boolean;
  compact?: boolean;
  testId?: string;
  className?: string;
  onPointerDown: () => void;
  onPointerUp: () => void;
}) {
  const { t } = useServices();
  const label = phase === 'recording'
    ? t('composer.voice.stopAndTranscribe')
    : phase === 'transcribing'
      ? t('composer.voice.cancel')
      : t('composer.voice.buttonLabel');
  const tip = phase === 'recording'
    ? t('composer.voice.stopAndTranscribe')
    : t(mac ? 'composer.voice.tooltipMac' : 'composer.voice.tooltipWin');

  return (
    <button
      type="button"
      className={
        'composer-mic'
        + (compact ? ' compact' : '')
        + (phase === 'recording' ? ' recording' : phase === 'transcribing' ? ' transcribing' : '')
        + (className ? ' ' + className : '')
      }
      data-testid={testId}
      aria-label={label}
      aria-pressed={phase === 'recording'}
      title={tip}
      disabled={disabled}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        onPointerDown();
      }}
      onPointerUp={onPointerUp}
      onKeyDown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          onPointerDown();
        }
      }}
    >
      <svg className="composer-mic-svg" viewBox="0 0 24 24" width={compact ? 13 : 14} height={compact ? 13 : 14} aria-hidden="true">
        <rect x="9" y="2" width="6" height="12" rx="3" />
        <path d="M5 10a7 7 0 0 0 14 0M12 17v4M8 21h8" />
      </svg>
    </button>
  );
});

export const VoiceStatusBar = memo(function VoiceStatusBar({
  phase,
  levels,
  partial,
  seconds,
  permissionDenied,
  voiceError,
  handsFree = false,
  onStop,
  onCancel,
  onOpenSettings,
  onDismissPermission,
  onDismissError,
}: {
  phase: VoicePhase;
  levels: readonly number[];
  partial: string;
  seconds: number;
  permissionDenied: boolean;
  voiceError: string | null;
  handsFree?: boolean;
  onStop: () => void;
  onCancel: () => void;
  onOpenSettings: () => void;
  onDismissPermission: () => void;
  onDismissError: () => void;
}) {
  const { t } = useServices();

  if (permissionDenied) {
    return (
      <div className="composer-voice-permission" data-testid="voice-permission-banner" role="alert">
        <Icon name="triangle-alert" size={13} weight={2} />
        <span>{t('composer.voice.permissionGuidance')}</span>
        <button type="button" className="composer-text-button" onClick={onOpenSettings}>
          {t('composer.voice.openSettings')}
        </button>
        <button type="button" className="composer-icon-button" aria-label={t('settings.closeButton')} onClick={onDismissPermission}>
          ×
        </button>
      </div>
    );
  }

  if (voiceError && phase === 'idle') {
    return (
      <div className="composer-voice-error" data-testid="voice-error-banner" role="alert">
        <span>{voiceError}</span>
        <button type="button" className="composer-icon-button" aria-label={t('settings.closeButton')} onClick={onDismissError}>
          ×
        </button>
      </div>
    );
  }

  if (phase === 'idle') return null;

  return (
    <div className={'composer-voice-bar ' + phase} data-testid="composer-voice-bar" role="status" aria-live="polite">
      {phase === 'recording' ? (
        <>
          <span className="composer-voice-dot" aria-hidden="true" />
          <div className="composer-voice-wave" data-testid="voice-waveform" aria-hidden="true">
            {levels.map((lvl, idx) => (
              <span key={idx} className="composer-voice-wave-bar" style={{ height: `${Math.round(lvl * 16)}px` }} />
            ))}
          </div>
          <span className="composer-voice-timer">{formatVoiceDuration(seconds)}</span>
          {handsFree && (
            <span className="composer-voice-handsfree" data-testid="voice-handsfree-badge">
              {t('composer.voice.handsFreeBadge')}
            </span>
          )}
          <span className="composer-voice-partial">{partial || t('composer.voice.listening')}</span>
          <button type="button" className="composer-icon-button" data-testid="voice-cancel" onClick={onCancel}>
            {t('composer.voice.cancel')}
          </button>
          <button type="button" className="composer-text-button" data-testid="voice-finish" onClick={onStop}>
            {t('composer.voice.done')}
          </button>
        </>
      ) : (
        <>
          <span className="guided-spinner" aria-hidden="true" />
          <span className="composer-voice-partial">{partial || t('composer.voice.transcribing')}</span>
          <button type="button" className="composer-text-button" data-testid="voice-cancel" onClick={onCancel}>
            {t('composer.voice.cancel')}
          </button>
        </>
      )}
    </div>
  );
});

export interface VoiceFieldMicProps {
  /** Unique identifier for this text field (used to route native speech events). */
  fieldId: string;
  /** Optional pane id for workspace vocabulary hints. */
  paneId?: string;
  disabled?: boolean;
  /** Called with recognized text for the caller to insert into its field. */
  onDictated: (text: string) => void;
  testId?: string;
  className?: string;
}

/**
 * Reusable compact mic button + inline status strip (`MC-292`) for secondary text fields
 * (loop creation, bot memory, bot wizard). Hides itself when voice input is disabled in Settings.
 */
export const VoiceFieldMic = memo(function VoiceFieldMic({
  fieldId,
  paneId,
  disabled = false,
  onDictated,
  testId = 'voice-field-mic',
  className,
}: VoiceFieldMicProps) {
  const { store } = useServices();
  const subscribeVoice = useCallback((onChange: () => void) => (store ? store.subscribe(onChange) : () => {}), [store]);
  const readVoiceEnabled = useCallback(() => (store ? store.getState().snapshot?.voiceEnabled !== false : true), [store]);
  const voiceEnabled = useSyncExternalStore(subscribeVoice, readVoiceEnabled, readVoiceEnabled);
  const mac = hostCapabilities()?.platform === 'macos';
  const targetId = paneId ? `${paneId}:field:${fieldId}` : `field:${fieldId}`;
  const voice = useComposerVoice({
    paneId: targetId,
    mac,
    disabled: disabled || !voiceEnabled,
    onDictated,
  });

  // Allow Escape to cancel active field dictation cleanly.
  useEffect(() => {
    if (voice.phase === 'idle') return undefined;
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        voice.stopVoice(true);
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [voice]);

  if (!voiceEnabled) return null;

  const hasStatus = voice.phase !== 'idle' || voice.permissionDenied || Boolean(voice.voiceError);

  return (
    <span className={'voice-field-mic' + (className ? ' ' + className : '')} data-testid={testId + '-wrap'}>
      <VoiceMicButton
        phase={voice.phase}
        mac={mac}
        disabled={disabled}
        compact
        testId={testId}
        onPointerDown={voice.onMicPointerDown}
        onPointerUp={voice.onMicPointerUp}
      />
      {hasStatus && (
        <span className="voice-field-status">
          <VoiceStatusBar
            phase={voice.phase}
            levels={voice.levels}
            partial={voice.partial}
            seconds={voice.seconds}
            permissionDenied={voice.permissionDenied}
            voiceError={voice.voiceError}
            onStop={() => voice.stopVoice(false)}
            onCancel={() => voice.stopVoice(true)}
            onOpenSettings={voice.openPermissionSettings}
            onDismissPermission={voice.dismissPermission}
            onDismissError={voice.dismissError}
          />
        </span>
      )}
    </span>
  );
});
