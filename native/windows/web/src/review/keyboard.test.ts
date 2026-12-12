// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import type { ShellModel } from '../shell/types';
import { ReviewPanel } from './ReviewPanel';
import { setReviewOpen } from './queue';

it('puts answers next in the tab order and restores neutral focus when a decision leaves', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const store = new Store();
  const shell = (ids: string[]) => store.dispatch({ kind: 'shell', shell: {
    panes: ids.map(id => ({ id, title: id, waiting: 1 })), workspaces: [],
  } as unknown as ShellModel });
  const call = vi.fn(async (method: string) => {
    if (method === 'reviewQueue') return { items: [], count: 0 };
    if (method === 'cards') return [{ kind: 'permission', requestId: 'req', fields: [], title: 'Tool', tool: 'demo',
      deny: 'No', allowOnce: 'Yes', canAllow: true, rawJson: '', inputJson: '', onceOnly: '' }];
    return true;
  });
  const services = { bridge: { call }, store, t: (key: string) => key } as unknown as AppServices;
  const root = createRoot(document.createElement('div'));
  try {
    shell(['a', 'b']);
    setReviewOpen(true);
    await act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(ReviewPanel))));
    const first = document.querySelector<HTMLButtonElement>('.review-decision')!;
    await act(async () => first.click());
    const deny = first.nextElementSibling!.querySelector<HTMLButtonElement>('[data-answer=deny]')!;
    const details = first.nextElementSibling!.querySelector<HTMLButtonElement>('.card-fold')!;
    details.focus();
    act(() => { details.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true })); });
    expect(document.activeElement).toBe(deny);
    await act(async () => deny.click());
    expect(call).toHaveBeenCalledWith('permissionAnswer', { paneId: 'a', requestId: 'req', allow: false });
    await act(async () => shell(['b']));
    expect(document.activeElement?.getAttribute('data-testid')).toBe('review-refresh');
    expect(document.querySelector('.review-decision')?.getAttribute('aria-expanded')).toBe('false');
    expect(document.querySelector('[data-answer]')).toBeNull();
  } finally {
    act(() => { root.unmount(); setReviewOpen(false); });
    vi.unstubAllGlobals();
  }
});
