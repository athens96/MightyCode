// @vitest-environment jsdom
// MC-426: the card after Claude Code stopped a conversation another sign-in began: two ways on and a close, each the host's action.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { Cards } from './Cards';
import type { AccountSwitchCard } from './types';

const host = document.createElement('div');
const call = vi.fn(async () => null);
const store = new Store();
const services = { bridge: { call }, store, t: translator([ko]) } as unknown as AppServices;
const stopped: AccountSwitchCard = {
  kind: 'accountSwitch', title: 'Claude Code · 다른 계정에서 시작한 대화라 멈췄습니다', lines: ['이 대화는…', '고르기 전에는…'],
};
let root: ReturnType<typeof createRoot>;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  call.mockClear();
  root = createRoot(host);
  act(() => store.dispatch({ kind: 'cards', paneId: 'p', cards: [stopped] }));
  act(() => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(Cards, { paneId: 'p' }))));
});
afterEach(() => {
  act(() => root.unmount());
  vi.unstubAllGlobals();
});

it('offers continuing on this sign-in first, branching second, and sends nothing until a click', () => {
  const card = host.querySelector('[data-card="accountSwitch"]')!;
  expect(card.textContent).toContain(stopped.title);
  const buttons = [...card.querySelectorAll<HTMLButtonElement>('.card-button')];
  expect(buttons.map((b) => b.textContent)).toEqual([ko['accountSwitch.continue'], ko['accountSwitch.fork']]);
  expect(buttons[0]!.classList.contains('prominent')).toBe(true);
  expect(call).not.toHaveBeenCalledWith('accountSwitchAction', expect.anything());
  act(() => buttons[0]!.click());
  expect(call).toHaveBeenLastCalledWith('accountSwitchAction', { paneId: 'p', action: 'continue' });
});

it('branches into a copy or closes the card', async () => {
  const card = host.querySelector('[data-card="accountSwitch"]')!;
  await act(async () => card.querySelectorAll<HTMLButtonElement>('.card-button')[1]!.click());
  expect(call).toHaveBeenLastCalledWith('accountSwitchAction', { paneId: 'p', action: 'fork' });
  await act(async () => card.querySelector<HTMLButtonElement>('.login-dismiss')!.click());
  expect(call).toHaveBeenLastCalledWith('accountSwitchAction', { paneId: 'p', action: 'dismiss' });
});

it('shows why the last try did not start', () => {
  act(() => store.dispatch({ kind: 'cards', paneId: 'p', cards: [{ ...stopped, note: '다시 보내지 못했습니다: busy' }] }));
  expect(host.querySelector('[data-card="accountSwitch"] .tone-wait')!.textContent).toBe('다시 보내지 못했습니다: busy');
});
