/** Desktop Read Answers Aloud (`MC-292`): strips markdown/code noise and speaks final assistant answers via `window.speechSynthesis`. */

import type { LogEntry } from '../store/models';

export interface SpeechSynthesisDriver {
  speak(text: string, lang: string, onEnd: () => void): boolean;
  cancel(): void;
}

let testDriver: SpeechSynthesisDriver | null | undefined;
let speaking = false;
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
  for (let i = logs.length - 1; i >= 0; i--) {
    const entry = logs[i];
    if (!entry) continue;
    if (entry.kind === 'user') return null;
    if (entry.kind === 'assistant' && !entry.activity) {
      if (extractSpeakableText(entry.text).length > 0) {
        return entry;
      }
    }
  }
  return null;
}

function browserSpeak(text: string, lang: string, onEnd: () => void): boolean {
  if (typeof window === 'undefined' || !('speechSynthesis' in window) || typeof SpeechSynthesisUtterance === 'undefined') {
    return false;
  }
  try {
    window.speechSynthesis.cancel();
    const utterance = new SpeechSynthesisUtterance(text);
    utterance.lang = lang;
    utterance.onend = onEnd;
    utterance.onerror = onEnd;
    window.speechSynthesis.speak(utterance);
    return true;
  } catch {
    return false;
  }
}

export function isReadingAloud(): boolean {
  return speaking;
}

export function subscribeReadAloud(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function stopReadAloud(): void {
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

export function speakAnswer(markdown: string, lang: string): boolean {
  const prose = extractSpeakableText(markdown);
  if (!prose) return false;
  stopReadAloud();
  const finish = () => {
    if (speaking) {
      speaking = false;
      notify();
    }
  };
  speaking = true;
  notify();
  const started = testDriver !== undefined
    ? (testDriver?.speak(prose, lang, finish) ?? false)
    : browserSpeak(prose, lang, finish);
  if (!started) {
    speaking = false;
    notify();
  }
  return started;
}
