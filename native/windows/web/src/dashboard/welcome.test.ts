// @vitest-environment jsdom
// The first screen without a project shows its words, never their keys, on the Mac and elsewhere (MC-591).
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import ja from '@locales/ja.json';
import ko from '@locales/ko.json';
import zh from '@locales/zh.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { applyHostPush, resetHostCapabilities } from '../slot/host';
import { Store } from '../store/store';
import { Welcome } from './Dashboard';

const container = document.createElement('div');
let root: ReturnType<typeof createRoot>;
const text = (selector: string) => container.querySelector(selector)!.textContent;

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  document.body.append(container);
  root = createRoot(container);
});
afterEach(() => {
  act(() => root.unmount());
  container.remove();
  resetHostCapabilities();
  vi.unstubAllGlobals();
});

// Each language alone, without its fallbacks, so a word one language lacks shows as its key.
describe.each(Object.entries({ ko, en, ja, zh }))('the welcome in %s', (_, words) => {
  it.each([
    ['macos', '⌘O', 'macOS'],
    ['windows', 'Ctrl+O', 'Windows'],
  ])('shows its words on %s', (platform, key, system) => {
    applyHostPush({ kind: 'host', platform, surfaces: { terminal: 'web' } });
    act(() => root.render(createElement(ServicesContext.Provider,
      { value: { bridge: { call: vi.fn(() => Promise.resolve(null)) }, store: new Store(), t: translator([words]) } as unknown as AppServices },
      createElement(Welcome, { setupNeeded: true }))));
    expect(container.innerHTML).not.toContain('layout.welcome.');
    expect(text('.welcome-body')).toContain('Claude');
    expect(text('.welcome-shortcuts')).toContain(key);
    expect(text('.welcome-footer')).toContain(system);
  });
});
