import * as SecureStore from 'expo-secure-store';

import { setSecretItem, type SecretStore } from '@/lib/host-secrets';

/** SecureStore key for mobile voice preferences (`MC-292`). */
export const VOICE_SETTINGS_KEY = 'mightyclaude.voice.v1';

export interface MobileVoiceSettings {
  /** Read final assistant answers aloud via `expo-speech` (off by default). */
  readAloud: boolean;
}

export const DEFAULT_VOICE_SETTINGS: MobileVoiceSettings = { readAloud: false };

export function parseMobileVoiceSettings(text: string | null): MobileVoiceSettings {
  if (text === null) return DEFAULT_VOICE_SETTINGS;
  try {
    const value = JSON.parse(text) as { readAloud?: unknown } | null;
    if (value === null || typeof value !== 'object') return DEFAULT_VOICE_SETTINGS;
    return { readAloud: value.readAloud === true };
  } catch {
    return DEFAULT_VOICE_SETTINGS;
  }
}

export function createMobileVoiceSettings(store: SecretStore) {
  let current = DEFAULT_VOICE_SETTINGS;
  const listeners = new Set<() => void>();

  const tell = (): void => {
    for (const listener of listeners) {
      try {
        listener();
      } catch {
        // One broken listener must not block others.
      }
    }
  };

  let changed = false;
  const ready = store
    .getItemAsync(VOICE_SETTINGS_KEY)
    .then((text) => {
      const loaded = parseMobileVoiceSettings(text);
      if (changed || loaded.readAloud === current.readAloud) return;
      current = loaded;
      tell();
    })
    .catch(() => undefined);

  let queue: Promise<void> = ready;

  function setReadAloud(readAloud: boolean): Promise<void> {
    changed = true;
    current = { ...current, readAloud };
    tell();
    const snapshot = JSON.stringify(current);
    const done = queue.then(() => setSecretItem(store, VOICE_SETTINGS_KEY, snapshot).catch(() => undefined));
    queue = done;
    return done;
  }

  return {
    get: (): MobileVoiceSettings => current,
    ready,
    subscribe(listener: () => void): () => void {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    setReadAloud,
  };
}

export const mobileVoiceSettings = createMobileVoiceSettings(SecureStore);
