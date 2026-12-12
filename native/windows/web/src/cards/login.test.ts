// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { ComposerCard } from './Cards';
import type { LoginCard } from './types';

const host = document.createElement('div');
const call = vi.fn(async () => null);
const store = new Store();
const services = { bridge: { call }, store, t: translator([ko]) } as unknown as AppServices;
const idle: LoginCard = {
  kind: 'login', title: 'Codex CLI 로그인 후 요청을 다시 보냅니다', lines: [],
  buttons: ['login', 'resend'], loginEnabled: true, asksForCode: false,
};
let root: ReturnType<typeof createRoot>;
function show(state: Partial<LoginCard> = {}) {
  act(() => store.dispatch({ kind: 'cards', paneId: 'p', cards: [{ ...idle, ...state }] }));
}
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  call.mockClear();
  root = createRoot(host);
  show();
  act(() => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(ComposerCard, { paneId: 'p', kind: 'login' }))));
});
afterEach(() => {
  act(() => root.unmount());
  vi.unstubAllGlobals();
});
const click = (selector: string) => act(() => host.querySelector<HTMLButtonElement>(selector)!.click());
const sent = (action: string) => expect(call).toHaveBeenLastCalledWith('loginAction', { paneId: 'p', action });

it('shows one primary action and keeps resend separate from dismiss', () => {
  expect(host.querySelectorAll('.card-button')).toHaveLength(1);
  click('.prominent');
  sent('login');
  click('[aria-expanded]');
  click('.login-options button');
  sent('resend');
  expect(host.querySelector('.login-options')).toBeNull();
  click('.login-dismiss');
  sent('dismiss');
});
it('keeps browser approval and cancel available while terminal login is secondary', () => {
  show({ url: 'https://example.invalid/', buttons: ['cancel', 'terminal'] });
  click('.prominent');
  sent('openLink');
  click('[aria-expanded]');
  click('.login-options button');
  sent('terminal');
  click('.login-buttons .card-button:not(.prominent)');
  sent('cancel');
  show({ loginEnabled: false });
  expect(host.querySelector('.prominent')).toBeNull();
});
it('clears a pending code field on state changes and keeps Enter within the card', () => {
  show({ asksForCode: true, buttons: ['cancel'], url: 'https://example.invalid/' });
  const input = host.querySelector('input')!;
  expect(input.type).toBe('password');
  expect(host.querySelector<HTMLButtonElement>('.prominent')!.disabled).toBe(true);
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'fixture');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  act(() => { input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })); });
  expect(call).toHaveBeenCalledExactlyOnceWith('loginAction', { paneId: 'p', action: 'code', code: 'fixture' });
  expect(input.value).toBe('');
  click('[aria-expanded]');
  show();
  expect(host.querySelector('.login-options, input')).toBeNull();
});
