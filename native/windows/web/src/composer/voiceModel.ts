/** Pure state & formatting helpers for Desktop Voice Mode / Push-to-Talk (`MC-4`). */

export const WAVEFORM_BAR_COUNT = 16;
export const PTT_HOLD_THRESHOLD_MS = 260;
/** Hands-free auto-send silence threshold (`MC-292`): stop & send after ~1.5 s of silence. */
export const HANDS_FREE_SILENCE_MS = 1500;
/** Minimum normalized mic level considered active speech for hands-free silence detection. */
export const HANDS_FREE_SPEECH_LEVEL = 0.22;

const WEB_SPEECH_SESSION_FATAL_ERRORS = new Set(['network', 'not-allowed', 'service-not-allowed']);
let webSpeechFailedThisSession = false;

/** Returns true for WebView2 / browser Web Speech errors indicating no usable speech service this session. */
export function isWebSpeechSessionFatalError(errorCode: string): boolean {
  return WEB_SPEECH_SESSION_FATAL_ERRORS.has(errorCode);
}

export function markWebSpeechFailedForSession(): void {
  webSpeechFailedThisSession = true;
}

export function hasWebSpeechFailedForSession(): boolean {
  return webSpeechFailedThisSession;
}

/** Test helper to clear session-scoped Web Speech failure memory. */
export function resetWebSpeechSessionFailure(): void {
  webSpeechFailedThisSession = false;
}

/** Extracts the missing language tag from a native Windows `language-pack-missing:<lang>` error message. */
export function parseLanguagePackMissingError(message: string | undefined): string | null {
  if (!message) return null;
  const prefix = 'language-pack-missing:';
  if (!message.startsWith(prefix)) return null;
  const lang = message.slice(prefix.length).trim();
  return lang.length > 0 ? lang : null;
}

/** Resolves effective BCP-47 voice language from voice settings (`auto` follows the app language). */
export function resolveVoiceLanguage(voiceLanguage: string | undefined, appLanguage: string): string {
  const explicit = voiceLanguage?.trim();
  if (explicit && explicit !== 'auto') return explicit;
  if (appLanguage.startsWith('en')) return 'en-US';
  if (appLanguage.startsWith('ja')) return 'ja-JP';
  if (appLanguage.startsWith('zh')) return 'zh-CN';
  return 'ko-KR';
}

export interface ShortcutsKeyLike {
  key: string;
  code?: string;
  metaKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

/** `⇧⌘M` on macOS, `Ctrl+Shift+M` on Windows/Linux. */
export function isPushToTalkShortcut(event: ShortcutsKeyLike, mac: boolean): boolean {
  const primary = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (!primary || !event.shiftKey || event.altKey) return false;
  return event.key.toLowerCase() === 'm' || event.code === 'KeyM';
}

/** Formats elapsed seconds as `0:04` or `1:23`. */
export function formatVoiceDuration(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const mins = Math.floor(whole / 60);
  const secs = whole % 60;
  return `${mins}:${secs < 10 ? '0' : ''}${secs}`;
}

/** Pads or trims rolling audio levels (`0..1`) into `count` normalized bar heights (`0.14..1.0`). */
export function normalizeWaveformBars(levels: readonly number[], count = WAVEFORM_BAR_COUNT): number[] {
  const out = new Array<number>(count).fill(0.14);
  const start = Math.max(0, levels.length - count);
  const offset = count - (levels.length - start);
  for (let i = start; i < levels.length; i++) {
    const raw = levels[i] ?? 0;
    const clamped = Number.isFinite(raw) ? Math.min(1, Math.max(0.14, raw)) : 0.14;
    out[offset + (i - start)] = clamped;
  }
  return out;
}

function isDistinctiveCodeHint(term: string): boolean {
  if (term.length < 4) return false;
  const hasMixed = /[A-Z]/.test(term) && /[a-z]/.test(term);
  const hasPunct = /[._-]/.test(term);
  return hasMixed || hasPunct;
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/** Applies spoken extension normalization (`dot tsx`, localized spoken dot) and exact workspace symbol casing on the web client. */
export function applyWorkspaceCodeHints(transcript: string, hints: readonly string[], spokenDot = 'dot'): string {
  const trimmed = transcript.trim();
  if (!trimmed) return '';
  const dotWord = spokenDot.trim();
  const dotGroup = dotWord && dotWord.toLowerCase() !== 'dot' ? `(?:dot|${escapeRegExp(dotWord)})` : 'dot';
  let text = trimmed.replace(
    new RegExp(`\\s+${dotGroup}\\s+(tsx|ts|jsx|js|rs|py|json|md|css|html|toml|yaml|yml)\\b`, 'gi'),
    '.$1',
  );

  const map = new Map<string, string>();
  for (const h of hints) {
    if (isDistinctiveCodeHint(h) && !map.has(h.toLowerCase())) {
      map.set(h.toLowerCase(), h);
    }
  }
  if (map.size === 0) return text;

  text = text.replace(/\b[A-Za-z_][A-Za-z0-9_.-]{2,}\b/g, (word) => {
    const exact = map.get(word.toLowerCase());
    if (exact) return exact;
    const withoutDot = word.endsWith('.') ? word.slice(0, -1) : null;
    if (withoutDot) {
      const base = map.get(withoutDot.toLowerCase());
      if (base) return base + '.';
    }
    return word;
  });
  return text;
}

/** Inserts `dictated` at `[selectionStart, selectionEnd]` (or appends at the end) with clean spacing around existing prose. */
export function insertDictatedText(
  currentDraft: string,
  dictated: string,
  selectionStart?: number | null,
  selectionEnd?: number | null,
  maxLength = 100_000,
): { text: string; cursor: number } {
  const clean = dictated.trim();
  if (!clean) {
    const pos = selectionEnd ?? currentDraft.length;
    return { text: currentDraft, cursor: pos };
  }
  const start = selectionStart === null || selectionStart === undefined
    ? currentDraft.length
    : Math.max(0, Math.min(selectionStart, currentDraft.length));
  const end = selectionEnd === null || selectionEnd === undefined
    ? start
    : Math.max(start, Math.min(selectionEnd, currentDraft.length));

  const before = currentDraft.slice(0, start);
  const after = currentDraft.slice(end);
  const needsLeadSpace = before.length > 0 && !/\s$/.test(before);
  const needsTrailSpace = after.length > 0 && !/^\s/.test(after) && !/^[.,!?;:)\]]/.test(after);
  const piece = (needsLeadSpace ? ' ' : '') + clean + (needsTrailSpace ? ' ' : '');
  const merged = (before + piece + after).slice(0, maxLength);
  const cursor = Math.min(merged.length, before.length + (needsLeadSpace ? 1 : 0) + clean.length);
  return { text: merged, cursor };
}

export type VoicePhase = 'idle' | 'recording' | 'transcribing';
export type VoiceMode = 'native' | 'web' | null;
export type PendingStartStop = 'none' | 'transcribe' | 'cancel';

export interface VoiceStartResult {
  started: boolean;
  stopped?: boolean;
  /** `cancelled`: it ended while it started (voice.rs). */
  reason?: string;
}

export interface NativeVoiceMessage {
  state?: string;
  level?: number;
  text?: string;
  error?: string;
}

export interface VoiceControllerHost {
  getDisabled(): boolean;
  getLanguage(): string;
  fetchHints(): Promise<string[] | undefined>;
  fetchNativeAvailable(): Promise<boolean>;
  startNative(language: string, hints: string[]): Promise<VoiceStartResult>;
  stopNative(cancel: boolean): Promise<void>;
  startWeb(language: string, hints: string[]): Promise<boolean>;
  stopWeb(cancel: boolean): void;
  onPhaseChange(phase: VoicePhase): void;
  onResetVisuals(): void;
  onClearErrors(): void;
  onPermissionDenied(): void;
  onError(message?: string): void;
  onLevel(level: number): void;
  onPartial(text: string): void;
  onDictated(text: string): void;
}

export interface VoiceController {
  getPhase(): VoicePhase;
  isStarting(): boolean;
  startVoice(): Promise<void>;
  stopVoice(cancel?: boolean): void;
  releasePushToTalk(heldMs: number): void;
  handleNativeEvent(msg: NativeVoiceMessage): void;
  onWebEnded(): void;
  dispose(): void;
}

/**
 * Pure async state machine for composer voice dictation & Push-to-Talk.
 * Coordinates in-flight `voiceHints` / `voiceStatus` / `voiceStart` RPCs with
 * early PTT releases, stop clicks, Escape cancellations, and host push events.
 */
export function createVoiceController(host: VoiceControllerHost): VoiceController {
  let phase: VoicePhase = 'idle';
  let mode: VoiceMode = null;
  let hints: string[] = [];
  let starting = false;
  let sessionSeq = 0;
  let latestStartSeq = 0;
  /** The last start that reached the host: only a newer one takes the microphone from it. */
  let nativeStartSeq = 0;
  let pendingStopDuringStart: PendingStartStop = 'none';
  const currentPendingStop = (): PendingStartStop => pendingStopDuringStart;

  const setPhase = (next: VoicePhase) => {
    phase = next;
    host.onPhaseChange(next);
  };

  const startVoice = async () => {
    if (host.getDisabled() || phase !== 'idle' || starting) return;
    starting = true;
    pendingStopDuringStart = 'none';
    const seq = ++sessionSeq;
    latestStartSeq = seq;
    host.onClearErrors();
    host.onResetVisuals();

    const runWebStart = async (bcp47: string) => {
      let webStarted = false;
      try {
        webStarted = await host.startWeb(bcp47, hints);
      } catch {
        if (seq === sessionSeq) {
          setPhase('idle');
          host.onResetVisuals();
        }
        return;
      }
      if (!webStarted) return;
      const cancelledDuringWebStart = seq !== sessionSeq || currentPendingStop() === 'cancel';
      const stoppedDuringWebStart = currentPendingStop() === 'transcribe';
      if (cancelledDuringWebStart) {
        if (latestStartSeq === seq) {
          host.stopWeb(true);
        }
        if (seq === sessionSeq) {
          setPhase('idle');
          host.onResetVisuals();
        }
        return;
      }
      mode = 'web';
      if (stoppedDuringWebStart) {
        setPhase('transcribing');
        host.stopWeb(false);
        return;
      }
      setPhase('recording');
    };

    try {
      const bcp47 = host.getLanguage();
      try {
        const nextHints = await host.fetchHints();
        if (seq !== sessionSeq || pendingStopDuringStart !== 'none') return;
        if (nextHints) hints = nextHints;
      } catch {
        // Optional hints call.
      }
      if (seq !== sessionSeq || pendingStopDuringStart !== 'none') return;

      let nativeAvailable = false;
      try {
        nativeAvailable = await host.fetchNativeAvailable();
      } catch {
        nativeAvailable = false;
      }
      if (seq !== sessionSeq || pendingStopDuringStart !== 'none') return;

      if (nativeAvailable) {
        mode = 'native';
        setPhase('recording');
        let started: VoiceStartResult | undefined;
        nativeStartSeq = seq;
        try {
          started = await host.startNative(bcp47, hints);
        } catch {
          if (seq !== sessionSeq || pendingStopDuringStart !== 'none') {
            if (seq === sessionSeq) {
              setPhase('idle');
              host.onResetVisuals();
            }
            return;
          }
          setPhase('idle');
          mode = null;
          await runWebStart(bcp47);
          return;
        }

        const cancelledDuringStart = seq !== sessionSeq || currentPendingStop() === 'cancel';
        const stoppedDuringStart = currentPendingStop() === 'transcribe';
        if (cancelledDuringStart) {
          if (started?.started && !started.stopped && nativeStartSeq === seq) {
            void host.stopNative(true).catch(() => {});
          }
          if (seq === sessionSeq) {
            setPhase('idle');
            host.onResetVisuals();
          }
          return;
        }
        if (stoppedDuringStart) {
          if (started?.started) {
            setPhase('transcribing');
            if (!started.stopped) {
              void host.stopNative(false).catch(() => {
                if (seq === sessionSeq) {
                  setPhase('idle');
                  host.onResetVisuals();
                }
              });
            }
          } else {
            setPhase('idle');
            host.onResetVisuals();
          }
          return;
        }
        if (!started?.started) {
          setPhase('idle');
          mode = null;
          // It ended while it started (the microphone denied, an input error): said by its own push, and no other engine takes over.
          if (started?.reason === 'cancelled') {
            host.onResetVisuals();
            return;
          }
          await runWebStart(bcp47);
        }
        return;
      }

      await runWebStart(bcp47);
    } finally {
      if (seq === sessionSeq) {
        starting = false;
        pendingStopDuringStart = 'none';
      }
    }
  };

  const stopVoice = (cancel = false) => {
    if (starting) {
      if (cancel) {
        pendingStopDuringStart = 'cancel';
        sessionSeq += 1;
        starting = false;
        setPhase('idle');
        host.onResetVisuals();
      } else {
        if (pendingStopDuringStart === 'none') {
          pendingStopDuringStart = 'transcribe';
        }
        if (mode === 'native' && phase === 'recording') {
          setPhase('transcribing');
        }
      }
      return;
    }
    if (phase === 'idle') return;
    if (cancel) {
      sessionSeq += 1;
    }
    if (mode === 'native') {
      if (cancel) {
        setPhase('idle');
        host.onResetVisuals();
      } else {
        setPhase('transcribing');
      }
      void host.stopNative(cancel).catch(() => {
        setPhase('idle');
        host.onResetVisuals();
      });
      return;
    }
    host.stopWeb(cancel);
    if (cancel) {
      setPhase('idle');
      host.onResetVisuals();
    } else {
      setPhase('transcribing');
    }
  };

  const releasePushToTalk = (heldMs: number) => {
    if (heldMs >= PTT_HOLD_THRESHOLD_MS && (starting || phase === 'recording')) {
      stopVoice(false);
    }
  };

  const handleNativeEvent = (msg: NativeVoiceMessage) => {
    if (msg.state === 'recording') {
      if (pendingStopDuringStart !== 'none' || (!starting && phase !== 'recording')) {
        return;
      }
      setPhase('recording');
      host.onClearErrors();
    } else if (msg.state === 'level' && typeof msg.level === 'number') {
      host.onLevel(msg.level);
    } else if (msg.state === 'partial') {
      host.onPartial(msg.text ?? '');
    } else if (msg.state === 'transcribing') {
      if (phase !== 'idle' || starting) {
        setPhase('transcribing');
      }
    } else if (msg.state === 'result') {
      setPhase('idle');
      host.onResetVisuals();
      const text = (msg.text ?? '').trim();
      if (text.length > 0) host.onDictated(text);
    } else if (msg.state === 'cancelled') {
      setPhase('idle');
      host.onResetVisuals();
    } else if (msg.state === 'permissionDenied') {
      setPhase('idle');
      host.onResetVisuals();
      host.onPermissionDenied();
    } else if (msg.state === 'error') {
      setPhase('idle');
      host.onResetVisuals();
      host.onError(msg.error);
    }
  };

  const onWebEnded = () => {
    setPhase('idle');
    host.onResetVisuals();
  };

  const dispose = () => {
    sessionSeq += 1;
    starting = false;
    pendingStopDuringStart = 'cancel';
    host.stopWeb(true);
    if (mode === 'native' && phase !== 'idle') {
      void host.stopNative(true).catch(() => {});
    }
    phase = 'idle';
  };

  return {
    getPhase: () => phase,
    isStarting: () => starting,
    startVoice,
    stopVoice,
    releasePushToTalk,
    handleNativeEvent,
    onWebEnded,
    dispose,
  };
}
