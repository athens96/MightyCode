/** Desktop Read Answers Aloud (`MC-292`): strips markdown/code noise and speaks final assistant answers via `window.speechSynthesis`. */

import type { LogEntry } from '../store/models';

export interface SpeechSynthesisDriver {
  speak(text: string, lang: string, onEnd: () => void): boolean;
  cancel(): void;
}

let testDriver: SpeechSynthesisDriver | null | undefined;
let speaking = false;
/** The pane whose answer the current utterance reads (`speakAnswer`'s owner), so closing another pane leaves it be. */
let owner: string | null = null;
/** Counts utterances, so a cancelled one's late end does not end the one that replaced it. */
let utterance = 0;
const listeners = new Set<() => void>();

function notify(): void {
  for (const listener of listeners) {
    try {
      listener();
    } catch {
      // Ignore individual subscriber errors.
    }
  }
}

/** Test seam for Vitest suites to exercise read-aloud without a real browser speechSynthesis engine. */
export function setTestSpeechSynthesisDriver(driver: SpeechSynthesisDriver | null | undefined): void {
  testDriver = driver;
  speaking = false;
  owner = null;
  notify();
}

/** Converts Markdown reply text into clean spoken prose (fenced code blocks removed, inline markup stripped). */
export function extractSpeakableText(markdown: string): string {
  if (!markdown) return '';
  let text = markdown
    // Remove fenced code blocks completely so TTS reads only prose.
    .replace(/```[\s\S]*?```/g, ' ')
    // Replace markdown links [label](url) with just label.
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    // Remove inline code backticks while keeping identifier names readable.
    .replace(/`([^`]+)`/g, '$1')
    // Strip markdown headings, blockquotes, list bullets, horizontal rules.
    .replace(/^[ \t]*#{1,6}[ \t]+/gm, '')
    .replace(/^[ \t]*>[ \t]?/gm, '')
    .replace(/^[ \t]*[-*+][ \t]+/gm, '')
    .replace(/^[ \t]*\d+\.[ \t]+/gm, '')
    .replace(/^[ \t]*[-*_]{3,}[ \t]*$/gm, ' ')
    // Strip bold/italic/strikethrough markers.
    .replace(/(\*\*|__|~~|\*|_)/g, '')
    // Collapse whitespace.
    .replace(/\s+/g, ' ')
    .trim();
  // Cap utterance length to avoid speechSynthesis silent stalls on giant responses.
  if (text.length > 4000) {
    text = text.slice(0, 4000).trim();
  }
  return text;
}

/** Finds the final non-activity assistant reply from the latest turn in `logs`. */
export function findFinalAssistantEntry(logs: readonly LogEntry[]): LogEntry | null {
  // MC-326: a turn's Codex final answer is its answer; commentary is read only when nothing else was said.
  let latest: LogEntry | null = null;
  let answer: LogEntry | null = null;
  for (let i = logs.length - 1; i >= 0; i--) {
    const entry = logs[i];
    if (!entry) continue;
    if (entry.kind === 'user') break;
    if (entry.kind === 'assistant' && !entry.activity && extractSpeakableText(entry.text).length > 0) {
      if (entry.phase === 'finalAnswer') return entry;
      latest ??= entry;
      if (entry.phase !== 'commentary') answer ??= entry;
    }
  }
  return answer ?? latest;
}

function browserSpeak(text: string, lang: string, onEnd: () => void, onError: () => void): boolean {
  if (typeof window === 'undefined' || !('speechSynthesis' in window) || typeof SpeechSynthesisUtterance === 'undefined') {
    return false;
  }
  try {
    window.speechSynthesis.cancel();
    const utterance = new SpeechSynthesisUtterance(text);
    utterance.lang = lang;
    utterance.onend = onEnd;
    utterance.onerror = onError;
    window.speechSynthesis.speak(utterance);
    return true;
  } catch {
    return false;
  }
}

// A different pane can finish a turn while the microphone is waiting on permission,
// recording, or transcribing. Block both manual and automatic speech across all panes.
const dictating = new Set<object>();

export function isDictating(): boolean {
  return dictating.size > 0;
}

export function setDictating(source: object, active: boolean): void {
  const blocked = isDictating();
  if (active) dictating.add(source);
  else dictating.delete(source);
  if (blocked === isDictating()) return;
  if (active) stopReadAloud();
  notify();
}

// An overlay may own the speaker while code panes continue their work in the background.
let automaticSpeechHolds = 0;

export function holdAutomaticSpeech() {
  automaticSpeechHolds++;
  if (automaticSpeechHolds === 1 && speaking) stopReadAloud();
  return () => { automaticSpeechHolds--; };
}

export function automaticSpeechHeld() {
  return automaticSpeechHolds > 0;
}

export function isReadingAloud(): boolean {
  return speaking;
}

/** Whether `paneId`'s answer is being read (or one read without a pane), for that pane's stop bar. */
export function isReadingAloudIn(paneId: string): boolean {
  return speaking && (owner === null || owner === paneId);
}

export function subscribeReadAloud(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * Stops the answer being read. With `paneId`, only when that pane's answer is the one being read (a closing pane stops its own
 * answer, never another pane's); without it, whatever is being read (the stop button, the setting turned off, the microphone).
 */
export function stopReadAloud(paneId?: string): void {
  if (paneId !== undefined && (!speaking || owner !== paneId)) return;
  owner = null;
  utterance += 1;
  if (testDriver !== undefined) {
    testDriver?.cancel();
  } else if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
    try {
      window.speechSynthesis.cancel();
    } catch {
      // Ignore WebView cleanup errors.
    }
  }
  if (speaking) {
    speaking = false;
    notify();
  }
}

/** Reads `markdown`'s prose aloud in `lang`, in place of whatever was being read; `paneId` is the pane whose answer it is. */
export function speakAnswer(markdown: string, lang: string, paneId?: string, onFailure?: () => void): boolean {
  if (isDictating()) return false;
  const prose = extractSpeakableText(markdown);
  if (!prose) return false;
  stopReadAloud();
  const mine = utterance;
  const finish = () => {
    if (mine !== utterance) return;
    owner = null;
    if (speaking) {
      speaking = false;
      notify();
    }
  };
  owner = paneId ?? null;
  speaking = true;
  notify();
  const started = testDriver !== undefined
    ? (testDriver?.speak(prose, lang, finish) ?? false)
    : browserSpeak(prose, lang, finish, () => {
      if (mine !== utterance || !speaking) return;
      finish();
      onFailure?.();
    });
  if (!started) {
    owner = null;
    speaking = false;
    notify();
  }
  return started;
}
