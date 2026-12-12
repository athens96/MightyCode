// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { BotThread } from './BotThread';

const room = { members: ['owner', 'review'], messages: [{ text: 'First task' }] };
const host = document.createElement('div');
const call = vi.fn<() => Promise<unknown>>();
const services = {
  bridge: { call }, store: { getState: () => ({}), subscribe: () => () => {} }, t: translator([en]),
} as unknown as AppServices;
let root: ReturnType<typeof createRoot>;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  root = createRoot(host);
  call.mockReset();
});
afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

async function openThread() {
  await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(BotThread, { pane: 'owner', handle: 'owner' }))));
}
function typeDraft(text: string) {
  const input = host.querySelector('textarea')!;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  return input;
}

it('keeps the next draft when a slow send completes', async () => {
  let finish!: () => void;
  const reply = new Promise<void>(resolve => { finish = resolve; });
  call.mockResolvedValueOnce({ ...room, status: 'paused' })
    .mockReturnValueOnce(reply.then(() => ({ ...room, status: 'running' })));
  await openThread();
  typeDraft('Continue');
  act(() => host.querySelector<HTMLButtonElement>('button.primary')!.click());
  expect(call).toHaveBeenCalledTimes(2);
  const input = typeDraft('Follow up');
  await act(async () => { finish(); await reply; });
  expect(input.value).toBe('Follow up');
});

it('offers a read-only retry after a failed poll and resumes updates without losing the draft', async () => {
  const running = { ...room, status: 'running' };
  call.mockResolvedValueOnce(running).mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(running)
    .mockResolvedValueOnce({ ...room, status: 'done' });
  await openThread();
  const input = typeDraft('Next task');
  await act(async () => { await vi.advanceTimersByTimeAsync(1500); });
  expect(host.textContent).toContain('First task');
  const retry = Array.from(host.querySelectorAll('button')).find(button => button.textContent === 'Try again');
  expect(retry).toBeDefined();
  await act(async () => retry!.click());
  expect(call).toHaveBeenCalledTimes(3);
  expect(call).toHaveBeenLastCalledWith('botThread', { paneId: 'owner' });
  expect(input.value).toBe('Next task');
  expect(host.textContent).not.toContain('Try again');
  await act(async () => { await vi.advanceTimersByTimeAsync(1500); });
  expect(host.querySelector<HTMLButtonElement>('button.primary')!.disabled).toBe(false);
});

it('restores the team and unsent text after the initial read fails', async () => {
  call.mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce({ ...room, status: 'paused' });
  await openThread();
  const input = typeDraft('Resume this task');
  const send = host.querySelector<HTMLButtonElement>('button.primary')!;
  expect(send.disabled).toBe(true);
  expect(host.querySelector('[role="status"]')!.textContent).toContain(en['botThread.readFailed']);
  await act(async () => host.querySelector<HTMLButtonElement>('button[type="button"]')!.click());
  expect(call).toHaveBeenLastCalledWith('botThread', { paneId: 'owner' });
  expect(host.textContent).toContain('@review');
  expect(input.value).toBe('Resume this task');
  expect(send.disabled).toBe(false);
});
