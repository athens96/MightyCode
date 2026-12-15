import * as SecureStore from 'expo-secure-store';
import { setSecretItem, type SecretStore } from '@/lib/host-secrets';

export const GLANCE_NAMES_KEY = 'mightycode.widget.names.v1';

/** A single explicit opt-in on this phone. A failed read, unexpected value, or a pending write cannot enable names. */
export function createGlanceSettings(store: SecretStore) {
  let showNames = false;
  let version = 0;
  const listeners = new Set<() => void>();
  const set = (next: boolean) => {
    if (showNames === next) return;
    showNames = next;
    for (const listener of listeners) listener();
  };
  const ready = store.getItemAsync(GLANCE_NAMES_KEY).then((text) => {
    if (!version) set(text === 'yes');
  }).catch(() => undefined);
  let queue = ready;
  return {
    ready,
    get: () => showNames,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    setShowNames(value: boolean): Promise<void> {
      const change = ++version;
      if (!value) set(false);
      const save = queue.then(async () => {
        if (value) return setSecretItem(store, GLANCE_NAMES_KEY, 'yes');
        // Forget a saved opt-in even if replacing the value fails during a keychain write.
        await setSecretItem(store, GLANCE_NAMES_KEY, 'no').catch(() => store.deleteItemAsync(GLANCE_NAMES_KEY));
      }).then(() => {
        if (version === change) set(value);
      });
      queue = save.catch(() => undefined);
      return save;
    },
  };
}

export const glanceSettings = createGlanceSettings(SecureStore);
