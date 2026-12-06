import * as SecureStore from 'expo-secure-store';

import { setSecretItem, type SecretStore } from '@/lib/host-secrets';

/** SecureStore key for which optional tabs the bottom bar shows. */
export const TAB_SETTINGS_KEY = 'mightyclaude.tabs.v1';

export interface TabSettings {
  /**
   * Whether the bottom bar shows the 봇 tab (MC-255). Bots are still a beta, so the tab is hidden
   * until the user turns it on in 설정; a bot push still opens the bots screen while it is hidden.
   */
  showBots: boolean;
}

export const DEFAULT_TAB_SETTINGS: TabSettings = { showBots: false };

export function parseTabSettings(text: string | null): TabSettings {
  if (text === null) return DEFAULT_TAB_SETTINGS;
  try {
    const value = JSON.parse(text) as { showBots?: unknown } | null;
    if (value === null || typeof value !== 'object') return DEFAULT_TAB_SETTINGS;
    return { showBots: value.showBots === true };
  } catch {
    return DEFAULT_TAB_SETTINGS;
  }
}

export function createTabSettings(store: SecretStore) {
  let current = DEFAULT_TAB_SETTINGS;
  const listeners = new Set<() => void>();

  const tell = (): void => {
    for (const listener of listeners) {
      try {
        listener();
      } catch {
        // One broken listener must not keep the others from hearing.
      }
    }
  };

  // Set before the read lands, a change wins over the stored value.
  let changed = false;
  const ready = store
    .getItemAsync(TAB_SETTINGS_KEY)
    .then((text) => {
      const loaded = parseTabSettings(text);
      if (changed || loaded.showBots === current.showBots) return;
      current = loaded;
      tell();
    })
    .catch(() => undefined);

  let queue: Promise<void> = ready;

  function setShowBots(showBots: boolean): Promise<void> {
    changed = true;
    current = { ...current, showBots };
    tell();
    const snapshot = JSON.stringify(current);
    const done = queue.then(() => setSecretItem(store, TAB_SETTINGS_KEY, snapshot).catch(() => undefined));
    queue = done;
    return done;
  }

  return {
    get: (): TabSettings => current,
    ready,
    subscribe(listener: () => void): () => void {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    setShowBots,
  };
}

export const tabSettings = createTabSettings(SecureStore);
