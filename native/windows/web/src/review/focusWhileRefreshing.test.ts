// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import type { ShellModel } from '../shell/types';
import { ReviewPanel } from './ReviewPanel';
import { setReviewOpen } from './queue';

(globalThis as any).IS_REACT_ACT_ENVIRONMENT = true;
const permission = (id: string) => [{ kind: 'permission', requestId: 'req-' + id, fields: [], title: 'Tool', tool: 'demo',
  deny: 'No', allowOnce: 'Yes', canAllow: true, rawJson: '', inputJson: '', onceOnly: '' }];

it('MC-349: focus goes to refresh when the selected request leaves while the queue is still being read', async () => {
  const store = new Store();
  const shell = (ids: string[]) => store.dispatch({ kind: 'shell', shell: { panes: ids.map(id => ({ id, title: id, waiting: 1 })), workspaces: [] } as unknown as ShellModel });
  // The review queue read is slow (git on a big repo): it does not answer during the test.
  const call = vi.fn((method: string, args?: any): Promise<unknown> => {
    if (method === 'reviewQueue') return new Promise(() => {});
    if (method === 'cards') return Promise.resolve(permission(args.paneId));
    return Promise.resolve(true);
  });
  const services = { bridge: { call }, store, t: (key: string) => key } as unknown as AppServices;
  const host = document.createElement('div'); document.body.appendChild(host);
  const root = createRoot(host);
  try {
    shell(['a', 'b']);
    setReviewOpen(true);
    await act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(ReviewPanel))));
    const first = document.querySelector<HTMLButtonElement>('.review-decision')!;
    await act(async () => first.click());
    const deny = document.querySelector<HTMLButtonElement>('[data-answer=deny]')!;
    deny.focus();
    await act(async () => deny.click());
    await act(async () => shell(['b']));
    const refresh = document.querySelector<HTMLButtonElement>('[data-testid=review-refresh]')!;
    expect(document.activeElement).toBe(refresh);
  } finally {
    act(() => { root.unmount(); setReviewOpen(false); });
    host.remove();
  }
});
