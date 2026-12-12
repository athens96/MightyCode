// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotThread } from './BotThread';

const host = document.createElement('div');
const call = vi.fn<() => Promise<unknown>>();
const state = { shell: { bots: ['owner', 'design', 'build', 'review', 'fifth'].map(handle => ({ id: handle, handle })) } };
const services = {
  bridge: { call }, store: { getState: () => state, subscribe: () => () => {} }, t: translator([en]),
} as unknown as AppServices;
let root: ReturnType<typeof createRoot>;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  root = createRoot(host);
  call.mockReset();
});
afterEach(() => {
  act(() => root.unmount());
  vi.unstubAllGlobals();
});
async function show(room: unknown) {
  call.mockResolvedValue(room);
  await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(BotThread, { pane: 'owner', handle: 'owner' }))));
}

it('keeps the owner selected, requires a teammate and caps the roster at four', async () => {
  await show(null);
  const boxes = host.querySelectorAll('input');
  const send = host.querySelector('button')!;
  expect(boxes[0]!.checked && boxes[0]!.disabled).toBe(true);
  const task = host.querySelector('textarea')!;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(task, 'Review');
    task.dispatchEvent(new Event('input', { bubbles: true }));
  });
  expect(send.disabled).toBe(true);
  for (const i of [1, 2, 3]) act(() => boxes[i]!.click());
  expect(send.disabled).toBe(false);
  expect(boxes[4]!.disabled).toBe(true);
  await act(async () => send.click());
  expect(call).toHaveBeenLastCalledWith('botThread', {
    action: 'start', paneId: 'owner', task: 'Review', members: ['owner', 'design', 'build', 'review'],
  });
});

it('restores the paused transcript without advancing or interpreting the answer as HTML', async () => {
  await show({ status: 'paused', next: 'design', members: ['owner', 'design'], messages: [{ handle: 'owner', text: '<img />' }] });
  expect(host.textContent).toContain('Reply to continue with @design');
  expect(host.textContent).toContain('<img />');
  expect(host.querySelector('img')).toBeNull();
  expect(call).toHaveBeenCalledExactlyOnceWith('botThread', { paneId: 'owner' });
  expect(host.querySelector('button')!.disabled).toBe(true);
});
