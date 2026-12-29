import * as SecureStore from 'expo-secure-store';

import { setSecretItem, type SecretStore } from '@/lib/host-secrets';

/** SecureStore key for the phone's Android live-progress notification preference. */
export const LIVE_PROGRESS_SETTINGS_KEY = 'mightyclaude.push.liveProgress.v1';

export interface LiveProgressSettings {
  /** Whether active work shows an Uber/KakaoMap-style live progress notification on Android. */
  enabled: boolean;
  /** MC-569: how several tasks are drawn: a card for each one, or one board that lists them all. */
  layout: LiveCardLayout;
}

export type LiveCardLayout = 'cards' | 'board';
export const LIVE_CARD_LAYOUTS: readonly LiveCardLayout[] = ['cards', 'board'];

export const DEFAULT_LIVE_PROGRESS_SETTINGS: LiveProgressSettings = {
  enabled: true,
  layout: 'cards',
};

export function parseLiveProgressSettings(text: string | null): LiveProgressSettings {
  if (text === null) return DEFAULT_LIVE_PROGRESS_SETTINGS;
  try {
    const value = JSON.parse(text) as { enabled?: unknown; layout?: unknown } | null;
    if (value === null || typeof value !== 'object') return DEFAULT_LIVE_PROGRESS_SETTINGS;
    return {
      enabled: typeof value.enabled === 'boolean' ? value.enabled : true,
      layout: value.layout === 'board' ? 'board' : 'cards',
    };
  } catch {
    return DEFAULT_LIVE_PROGRESS_SETTINGS;
  }
}

export function createLiveProgressSettings(store: SecretStore) {
  let current = DEFAULT_LIVE_PROGRESS_SETTINGS;
  let readFailed = false;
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

  const read = async (): Promise<LiveProgressSettings | null> => {
    try {
      const text = await store.getItemAsync(LIVE_PROGRESS_SETTINGS_KEY);
      readFailed = false;
      return parseLiveProgressSettings(text);
    } catch {
      readFailed = true;
      return null;
    }
  };

  const ready = read().then((loaded) => {
    if (loaded === null || (loaded.enabled === current.enabled && loaded.layout === current.layout)) return;
    current = loaded;
    tell();
  });

  let queue: Promise<void> = ready;

  function update(change: (now: LiveProgressSettings) => LiveProgressSettings): Promise<void> {
    const run = async (): Promise<void> => {
      if (readFailed) {
        const loaded = await read();
        if (loaded !== null) current = loaded;
      }
      current = change(current);
      const saved = readFailed
        ? Promise.resolve()
        : setSecretItem(store, LIVE_PROGRESS_SETTINGS_KEY, JSON.stringify(current)).catch(() => undefined);
      tell();
      await saved;
    };
    const done = queue.then(run);
    queue = done.catch(() => undefined);
    return done;
  }

  return {
    get: (): LiveProgressSettings => current,
    ready,
    subscribe(listener: () => void): () => void {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    update,
    setEnabled: (enabled: boolean): Promise<void> => update((now) => ({ ...now, enabled })),
    setLayout: (layout: LiveCardLayout): Promise<void> => update((now) => ({ ...now, layout })),
  };
}

export const liveProgressSettings = createLiveProgressSettings(SecureStore);
