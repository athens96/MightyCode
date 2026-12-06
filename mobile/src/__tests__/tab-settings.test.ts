// MC-255: the 봇 tab is hidden until 설정 › 봇 탭 보이기 turns it on, and the choice survives a restart.
jest.mock('expo-secure-store', () => ({
  getItemAsync: async () => null,
  setItemAsync: async () => undefined,
  deleteItemAsync: async () => undefined,
}));

import type { SecretStore } from '@/lib/host-secrets';
import { DEFAULT_TAB_SETTINGS, TAB_SETTINGS_KEY, createTabSettings, parseTabSettings } from '@/lib/tab-settings';

function memoryStore(initial: Record<string, string> = {}): SecretStore & { items: Map<string, string> } {
  const items = new Map(Object.entries(initial));
  return {
    items,
    getItemAsync: async (key) => items.get(key) ?? null,
    setItemAsync: async (key, value) => {
      items.set(key, value);
    },
    deleteItemAsync: async (key) => {
      items.delete(key);
    },
  };
}

describe('tab settings', () => {
  it('hides the 봇 tab by default and on anything it cannot read', () => {
    expect(DEFAULT_TAB_SETTINGS.showBots).toBe(false);
    expect(parseTabSettings(null).showBots).toBe(false);
    expect(parseTabSettings('not json').showBots).toBe(false);
    expect(parseTabSettings('{"showBots":"yes"}').showBots).toBe(false);
    expect(parseTabSettings('{"showBots":true}').showBots).toBe(true);
  });

  it('loads the stored choice and tells its listeners', async () => {
    const store = memoryStore({ [TAB_SETTINGS_KEY]: '{"showBots":true}' });
    const settings = createTabSettings(store);
    const heard = jest.fn();
    settings.subscribe(heard);
    await settings.ready;
    expect(settings.get().showBots).toBe(true);
    expect(heard).toHaveBeenCalled();
  });

  it('saves a change, and a change made before the read lands is kept', async () => {
    const store = memoryStore({ [TAB_SETTINGS_KEY]: '{"showBots":false}' });
    const settings = createTabSettings(store);
    const saved = settings.setShowBots(true);
    expect(settings.get().showBots).toBe(true);
    await saved;
    expect(settings.get().showBots).toBe(true);
    expect(JSON.parse(store.items.get(TAB_SETTINGS_KEY) ?? '{}')).toEqual({ showBots: true });
  });
});
