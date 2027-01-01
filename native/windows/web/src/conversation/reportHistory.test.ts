// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import type { AppSnapshot, RunSession } from '../store/models';
import { Store } from '../store/store';
import { Conversation } from './Conversation';

it('opens the original answers inside the windowed conversation without folding another request', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  const notice = (n: number) => `[Mighty Code notice n${n}] Your child child reported revision ${n}.`;
  const entries = [
    ['user', 'review'], ['user', notice(1)], ['assistant', 'first result'],
    ['user', notice(2)], ['assistant', 'second result'], ['user', 'new request'],
    ['user', notice(3)], ['assistant', 'third result'],
  ];
  const session = {
    id: 'p', workspaceId: 'w', kind: 'codex', provider: 'codex', status: 'completed',
    logs: entries.map(([kind, text], i) => ({ kind, text, id: String(i), timestamp: '' })),
  } as RunSession;
  const store = new Store();
  store.dispatch({ kind: 'snapshot', snapshot: { sessions: [session] } as AppSnapshot });
  const services = { store, bridge: { call: async () => null }, t: translator([ko]) } as unknown as AppServices;
  const host = document.createElement('div');
  const root = createRoot(host);
  try {
    await act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(Conversation, { session }))));
    expect(host.querySelectorAll('.report-summary')).toHaveLength(2);
    expect(host.textContent).not.toContain('first result');
    expect(host.textContent).toContain('second result');
    expect(host.textContent).toContain('third result');
    const toggle = host.querySelector<HTMLElement>('.report-summary summary')!;
    await act(async () => toggle.click());
    expect(host.textContent).toContain('first result');
    expect(host.querySelectorAll('.report-summary li')).toHaveLength(2);
    expect(host.textContent).toContain(notice(1));
    await act(async () => toggle.click());
    expect(host.textContent).not.toContain('first result');
    expect(host.textContent).toContain('new request');
  } finally {
    await act(async () => root.unmount());
    vi.unstubAllGlobals();
  }
});
