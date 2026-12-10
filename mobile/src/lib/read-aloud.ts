import * as Speech from 'expo-speech';
import type { LogEntry } from '@/api/types';
import { speechBcp47 } from '@/lib/voice';

export interface MobileTtsDriver {
  speak(text: string, lang: string, onEnd: () => void): void;
  stop(): void;
}

let testDriver: MobileTtsDriver | null | undefined;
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

/** Test seam for Jest suites to verify mobile read-aloud without native TTS. */
export function setTestMobileTtsDriver(driver: MobileTtsDriver | null | undefined): void {
  testDriver = driver;
  speaking = false;
  notify();
}

/** Strips fenced code blocks and markdown syntax so `expo-speech` reads only clean prose. */
export function extractMobileSpeakableText(markdown: string): string {
  if (!markdown) return '';
  let text = markdown
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/`([^`]+)`/g, '$1')
    .replace(/^[ \t]*#{1,6}[ \t]+/gm, '')
    .replace(/^[ \t]*>[ \t]?/gm, '')
    .replace(/^[ \t]*[-*+][ \t]+/gm, '')
    .replace(/^[ \t]*\d+\.[ \t]+/gm, '')
    .replace(/^[ \t]*[-*_]{3,}[ \t]*$/gm, ' ')
    .replace(/(\*\*|__|~~|\*|_)/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  if (text.length > 4000) {
    text = text.slice(0, 4000).trim();
  }
  return text;
}

/** Returns the final non-activity assistant entry from the latest turn in `entries`. */
export function findFinalMobileAssistantEntry(entries: readonly LogEntry[]): LogEntry | null {
  for (let i = entries.length - 1; i >= 0; i--) {
    const entry = entries[i];
    if (!entry) continue;
    if (entry.kind === 'user') return null;
    if (entry.kind === 'assistant' && !entry.activity) {
      if (extractMobileSpeakableText(entry.text).length > 0) {
        return entry;
      }
    }
  }
  return null;
}

export function isMobileReadingAloud(): boolean {
  return speaking;
}

export function subscribeMobileReadAloud(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function stopMobileReadAloud(): void {
  if (testDriver !== undefined) {
    testDriver?.stop();
  } else {
    try {
      void Speech.stop();
    } catch {
      // Ignore native stop errors when idle.
    }
  }
  if (speaking) {
    speaking = false;
    notify();
  }
}

export function speakMobileAnswer(markdown: string, appLang: string): boolean {
  const prose = extractMobileSpeakableText(markdown);
  if (!prose) return false;
  stopMobileReadAloud();
  const bcp47 = appLang.includes('-') ? appLang : speechBcp47(appLang);
  const finish = () => {
    if (speaking) {
      speaking = false;
      notify();
    }
  };
  speaking = true;
  notify();
  if (testDriver !== undefined) {
    if (!testDriver) {
      speaking = false;
      notify();
      return false;
    }
    testDriver.speak(prose, bcp47, finish);
    return true;
  }
  try {
    Speech.speak(prose, {
      language: bcp47,
      onDone: finish,
      onStopped: finish,
      onError: finish,
    });
    return true;
  } catch {
    speaking = false;
    notify();
    return false;
  }
}
