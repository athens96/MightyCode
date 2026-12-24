// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import type { RunSession } from '../store/models';
import { translator } from '../i18n/locale';
import { Composer } from './Composer';
import type { ComposerState } from './types';

const state = {
  paneId: 'p', kind: 'claude', attachments: [], primary: 'send', primaryEnabled: true,
  placeholderKey: 'composer.placeholder.idle', queue: { held: [], items: [] },
} as unknown as ComposerState;
const session = { id: 'p', kind: 'claude', provider: 'codex', draft: '확인해줘', status: 'idle', logs: [] } as unknown as RunSession;
const container = document.createElement('div');
let root: ReturnType<typeof createRoot>;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.useFakeTimers();
  root = createRoot(container);
});
afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
  vi.unstubAllGlobals();
});
async function mount(call: (name: string) => Promise<unknown>, current = session) {
  const store = new Store();
  const services = { bridge: { call }, store, t: translator([ko]) } as unknown as AppServices;
  await act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(Composer, { session: current }))));
  return store;
}
const input = () => container.querySelector('textarea')!;
const enter = () => act(() => { input().dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Enter' })); });
it('keeps typing available during runtime discovery, explains Enter and recovers on the host push', async () => {
  const call = vi.fn(async () => ({ ...state, primaryEnabled: false, checkingRuntime: true, placeholderKey: 'composer.placeholder.checkingRuntime' }));
  const store = await mount(call);
  expect(container.textContent).toContain('Codex · 준비 중');
  enter();
  expect(input().value).toBe(session.draft);
  expect(container.textContent).toContain('입력한 내용은 유지');
  expect(call).toHaveBeenCalledTimes(1);
  act(() => store.dispatch({ kind: 'composer', state }));
  expect(container.textContent).not.toContain('Codex · 준비 중');
});
it('retries a failed initial read and retains the draft until queue confirmation', async () => {
  const held = { ...state, hold: 'Codex', busy: true, primary: 'queue' };
  let resolve!: (value: unknown) => void;
  const receipt = new Promise<unknown>(done => { resolve = done; });
  const call = vi.fn().mockRejectedValueOnce(Error()).mockResolvedValueOnce(held).mockReturnValue(receipt);
  await mount(call);
  expect(container.textContent).toContain('불러오지 못했습니다');
  await act(async () => container.querySelector<HTMLButtonElement>('.composer-blocked button')!.click());
  expect(container.textContent).toContain('Codex 업데이트 중');
  act(() => vi.advanceTimersByTime(10000));
  expect(container.textContent).toContain('백그라운드에서 업데이트');
  enter();
  enter();
  expect(input().value).toBe(session.draft);
  expect(call.mock.calls.filter(([method]) => method === 'send')).toHaveLength(1);
  await act(async () => resolve({ state: held, outcome: 'queued', draft: '' }));
  expect(input().value).toBe('');
});

it('retains an unaccepted request and shows a failure', async () => {
  const store = await mount(vi.fn().mockResolvedValue(null).mockResolvedValueOnce(state).mockRejectedValueOnce(Error('연결 끊김')));
  await act(async () => { input().dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Enter' })); });
  expect(input().value).toBe(session.draft);
  expect(store.getState().pending.p?.[0]?.phase).toBe('failed');
});

it('keeps only the words typed after an accepted request, so the next Enter does not send it again', async () => {
  let resolve!: (value: unknown) => void;
  const receipt = new Promise<unknown>(done => { resolve = done; });
  const call = vi.fn().mockResolvedValueOnce(state).mockReturnValue(receipt);
  await mount(call);
  enter();
  const setValue = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
  act(() => { setValue.call(input(), '확인해줘 그리고'); input().dispatchEvent(new Event('input', { bubbles: true })); });
  await act(async () => resolve({ state, outcome: 'started', draft: '' }));
  expect(input().value).toBe('그리고');
});

it('says why Enter waits while attachments load on a busy pane', async () => {
  await mount(vi.fn().mockResolvedValue({ ...state, busy: true, primary: 'queue', attachmentsLoading: true }));
  enter();
  expect(input().value).toBe(session.draft);
  expect(container.textContent).toContain(ko['composer.hint.attachmentsLoading' as keyof typeof ko]);
});

it('explains the paused queue after an error without automatically restarting it', async () => {
  const queue = { held: [], items: [{ id: 'q', text: '다음', attachments: [], runNow: 'here' }] };
  const call = vi.fn().mockResolvedValue({ ...state, queue });
  await mount(call, { ...session, status: 'error' });
  expect(container.textContent).toContain(ko['queue.afterError']);
  expect(call).toHaveBeenCalledTimes(1);
});

const type = (value: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input(), value);
  input().dispatchEvent(new Event('input', { bubbles: true }));
});
const drafts = (call: ReturnType<typeof vi.fn>) => call.mock.calls.filter(([method]) => method === 'updateDraft').map(([, args]) => args.text);

it('keeps the words of a request the host did not start, though its answer holds none', async () => {
  const call = vi.fn().mockResolvedValueOnce(state).mockResolvedValue({ state, outcome: 'notStarted', draft: '' });
  await mount(call);
  await act(async () => { input().dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Enter' })); });
  expect(input().value).toBe(session.draft);
  expect(drafts(call)).toEqual([session.draft]);
});

it('never writes the draft of words already sent after them', async () => {
  const call = vi.fn().mockResolvedValueOnce(state).mockResolvedValue({ state, outcome: 'started', draft: '' });
  await mount(call);
  type('보낼 말');
  await act(async () => { input().dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Enter' })); });
  act(() => vi.advanceTimersByTime(5000));
  expect(input().value).toBe('');
  expect(drafts(call)).toEqual([]);
});

it('writes what was typed when its pane goes before the draft was saved', async () => {
  const call = vi.fn().mockResolvedValue(state);
  await mount(call);
  type('쓰던 말');
  expect(drafts(call)).toEqual([]);
  act(() => root.render(null));
  expect(drafts(call)).toEqual(['쓰던 말']);
});

it('stops the run with the button that shows Stop, sending nothing', async () => {
  const call = vi.fn().mockResolvedValue({ ...state, busy: true, primary: 'stop' });
  await mount(call, { ...session, draft: '' });
  await act(async () => container.querySelector<HTMLButtonElement>('[data-testid="composer-primary"]')!.click());
  expect(call.mock.calls.map(([method]) => method).filter((method) => method === 'stop' || method === 'send')).toEqual(['stop']);
});
