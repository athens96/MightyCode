// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { ReviewPanel } from './ReviewPanel';
import { ReviewEntry } from '../shell/Sidebar';
import { setReviewOpen, setReviewQueue } from './queue';

(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true;
const pane = (id: string, over: any = {}) => ({ id, workspaceId: 'ws', title: 'T-' + id, provider: 'claude', agentLabel: 'Claude', waiting: 1, wait: 'asks ' + id, attention: { kind: 'question', text: '', help: '' }, ...over });
const card = (id: string) => [{ kind: 'permission', requestId: 'req-' + id, title: 'P-' + id, tool: 'Bash', fields: [], canAllow: true, inputJson: '{}', rawJson: '{}', onceOnly: 'x', deny: 'Deny', allowOnce: 'Allow' }];

it('review panel and badge', async () => {
  const store = new Store();
  const call = vi.fn(async (m: string, a: any) => m === 'cards' ? card(a.paneId) : m === 'reviewQueue' ? { items: [], count: 0 } : null);
  const services = { bridge: { call }, store, t: translator([en]) } as unknown as AppServices;
  store.dispatch({ kind: 'shell', shell: { panes: [pane('A'), pane('B')] } as any });
  const host = document.createElement('div'); document.body.appendChild(host);
  const root = createRoot(host);
  await act(async () => { root.render(createElement(ServicesContext.Provider, { value: services }, createElement('div', null, createElement(ReviewEntry), createElement(ReviewPanel)))); });
  act(() => { setReviewQueue({ items: [], count: 3 } as any); });
  await act(async () => { setReviewOpen(true); });
  await act(async () => { (document.querySelectorAll('.review-decision')[0] as HTMLElement).click(); });

  const answer = document.querySelector('[data-answer]') as HTMLElement | null;
  (answer ?? document.querySelector('.card-host button') as HTMLElement).focus();
  await act(async () => { document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
  expect(document.querySelector('.review-waiting')).toBeNull();
});
