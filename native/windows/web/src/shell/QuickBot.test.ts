// @vitest-environment jsdom
import { act, createElement, StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { CaptureForm } from './QuickBot';

async function capture(asleep: boolean, accepted: boolean, files: File[] = []) {
  const root = createRoot(document.createElement('div'));
  const send = vi.fn(async () => accepted);
  const close = vi.fn();
  const initial = { paneId: 'bot1', files, text: files.length ? '' : 'https://example.org', immediate: true };
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const modal = Object.getOwnPropertyDescriptor(HTMLDialogElement.prototype, 'showModal');
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  try {
    await act(async () => root.render(createElement(StrictMode, null, createElement(CaptureForm, {
      initial, bots: [{ id: 'bot1', handle: 'one', asleep }], close, sendRequest: send, t: key => key,
    }))));
    return { send, close, content: document.body.textContent };
  } finally {
    await act(async () => root.unmount());
    if (modal) Object.defineProperty(HTMLDialogElement.prototype, 'showModal', modal);
    else Reflect.deleteProperty(HTMLDialogElement.prototype, 'showModal');
    vi.unstubAllGlobals();
  }
}

it('sends one direct drop to its target even when effects are replayed', async () => {
  const {send, close} = await capture(false, true);
  expect(send).toHaveBeenCalledExactlyOnceWith({paneId:'bot1',files:[],text:'https://example.org'});
  expect(close).toHaveBeenCalledOnce();
});
it('keeps refused drops editable and skips sleeping bots', async () => {
  const blocked = await capture(false, false);
  expect(blocked.content).toContain('bot.quick.blocked');
  expect(blocked.close).not.toHaveBeenCalled();
  expect((await capture(true, true)).send).not.toHaveBeenCalled();
});

it('sends a dropped image once and rejects an oversized file before reading it', async () => {
  const image = new File([new Uint8Array([1, 2, 3])], 'receipt.png', { type: 'image/png' });
  const { send } = await capture(false, true, [image]);
  expect(send).toHaveBeenCalledExactlyOnceWith({ paneId: 'bot1', text: '', files: [{ name: 'receipt.png', data: 'AQID' }] });
  const large = new File([new Uint8Array(5 * 1024 * 1024 + 1)], 'large.png');
  const blocked = await capture(false, true, [large]);
  expect(blocked.send).not.toHaveBeenCalled();
  expect(blocked.content).toContain('composer.attachment.fileTooLarge');
});
