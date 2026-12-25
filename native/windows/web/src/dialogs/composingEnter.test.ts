// @vitest-environment jsdom
// Hangul: the Enter that ends a composition finishes the word and does nothing else (MC-548).
import { act, createElement, type ComponentType } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import { NewFolder } from './WorkspaceCreate';
import { ConversationSearch } from './ConversationSearch';
vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
Element.prototype.scrollIntoView = () => {};
afterEach(() => document.body.replaceChildren());

async function open(component: unknown, dialog: object, call: (m: string) => unknown, field: string, text: string) {
  const host = document.createElement('div'); document.body.append(host);
  const calls: string[] = []; const answer = vi.fn();
  const bridge = { call: (m: string) => { calls.push(m); return Promise.resolve(call(m)); } };
  await act(async () => createRoot(host).render(createElement(ServicesContext.Provider, { value: { bridge, store: new Store(), t: (k: string) => k } as unknown as AppServices },
    createElement(component as ComponentType<Record<string, unknown>>, { id: 1, dialog, answer }))));
  const input = document.querySelector<HTMLInputElement>(`[data-testid="${field}"]`)!;
  await act(async () => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text); input.dispatchEvent(new Event('input', { bubbles: true })); });
  await act(async () => new Promise((r) => setTimeout(r, 600)));
  // WebKit: the Enter that ends the composition comes after compositionend, marked by key code 229 only.
  await act(async () => { input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', keyCode: 229, isComposing: false, bubbles: true, cancelable: true })); });
  return { calls, answer };
}
it('new folder: the Enter that ends a Hangul name makes no folder', async () => {
  const { calls } = await open(NewFolder, { type: 'newFolder', title: 'n', location: '/x', labels: { path: '{path}' } },
    (m) => m === 'createCheck' ? { target: '/x/한글', canCreate: true, canMake: true, ok: true, problem: null, message: null, state: 'ready' } : { outcome: 'created', path: '/x/한글' }, 'workspace-new-folder-name', '한글');
  expect(calls).not.toContain('makeFolder');
});
it('conversation search: the Enter that ends a Hangul word resumes nothing', async () => {
  const { answer } = await open(ConversationSearch, { type: 'conversationSearch', title: 's', path: '/x' },
    () => ({ count: 1, hits: [{ id: 'old', title: '한글', provider: 'claude', agent: 'a', date: 'd', snippet: '한글', matches: '1' }] }), 'conversation-search-field', '한글');
  expect(answer).not.toHaveBeenCalled();
});
