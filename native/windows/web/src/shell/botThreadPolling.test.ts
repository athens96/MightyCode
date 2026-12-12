// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { BotThread } from './BotThread';

const active = { status: 'running', members: ['owner', 'review'], messages: [] };
const done = { ...active, status: 'done', messages: [{ handle: 'review', text: 'Finished' }] };
const host = document.createElement('div');
const call = vi.fn<() => Promise<unknown>>();
const services = {
  bridge: { call }, store: { getState: () => ({}), subscribe: () => () => {} }, t: (key: string) => key,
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
async function advance(ms: number) {
  await act(async () => { await vi.advanceTimersByTimeAsync(ms); });
}

it('reads an active thread once on open and stops immediately on the final snapshot', async () => {
  call.mockResolvedValueOnce(active).mockResolvedValueOnce(active).mockResolvedValue(done);
  await openThread();
  await advance(1499);
  expect(call).toHaveBeenCalledTimes(1);
  await advance(1);
  expect(call).toHaveBeenCalledTimes(2);
  await advance(1500);
  expect(host.textContent).toContain('Finished');
  await advance(6000);
  expect(call).toHaveBeenCalledTimes(3);
});

it('uses the start reply until the next polling interval', async () => {
  call.mockResolvedValueOnce({ ...active, status: 'paused' }).mockResolvedValueOnce(active).mockResolvedValue(done);
  await openThread();
  const input = host.querySelector('textarea')!;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input, 'Continue');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => host.querySelector('button')!.click());
  expect(call).toHaveBeenCalledTimes(2);
  await advance(1500);
  expect(host.textContent).toContain('Finished');
  expect(call).toHaveBeenCalledTimes(3);
});
