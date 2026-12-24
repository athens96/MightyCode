// @vitest-environment jsdom
// What the window's dialogs answer the host. Quitting, closing a pane, deleting and signing out all ask through `confirm`: closing it
// any way but its first button must answer no.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import type { DialogRequest } from '../shell/types';
import { Store } from '../store/store';
import { Dialogs } from './Dialogs';

// The diff renderer draws in a browser only; the sheet's keys and calls are what is tested here.
vi.mock('../panes/files/DiffView', () => ({ DiffView: () => null }));

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
let store: Store;
let root: ReturnType<typeof createRoot>;

const open = async (dialog: DialogRequest, id = 7) => {
  await act(async () => root.render(createElement(ServicesContext.Provider,
    { value: { bridge: { call }, store, t: (key: string) => key } as unknown as AppServices }, createElement(Dialogs))));
  await act(async () => store.dispatch({ kind: 'dialog', id, dialog }));
};
const button = (words: string) => [...document.querySelectorAll('button')].find((item) => item.textContent === words)!;
const answers = () => call.mock.calls.filter(([method]) => method === 'dialogAnswer').map(([, args]) => args);
const key = (name: string) => act(async () => {
  document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true }));
});

const quit: DialogRequest = { type: 'confirm', title: '앱 종료', message: '실행 중', primary: '종료', close: '취소', defaultPrimary: false, destructive: true };

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  call.mockReset().mockResolvedValue(null);
  store = new Store();
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

it('answers yes only from the confirm button, for the dialog on screen', async () => {
  await open(quit);
  await act(async () => button('종료').click());
  expect(answers()).toEqual([{ id: 7, answer: true }]);
  expect(document.querySelector('[role="dialog"]')).toBeNull();
});

it('puts Enter on the button the host named', async () => {
  await open({ ...quit, destructive: false });
  expect(document.activeElement).toBe(button('취소'));
  await act(async () => button('취소').click());
  await open({ ...quit, defaultPrimary: true }, 8);
  expect(document.activeElement).toBe(button('종료'));
});

it('answers no from the other button and from Esc', async () => {
  await open(quit);
  await act(async () => button('취소').click());
  await open(quit, 8);
  await key('Escape');
  expect(answers()).toEqual([{ id: 7, answer: false }, { id: 8, answer: false }]);
});

it('forks with the uncommitted changes unless the person leaves them behind', async () => {
  const fork: DialogRequest = { type: 'paneFork', title: '새 worktree', message: '', carry: '변경 포함', canCarry: true, noChanges: '', fork: '갈라내기', cancel: '취소' };
  await open(fork);
  await act(async () => button('갈라내기').click());
  await open(fork, 8);
  await act(async () => document.querySelector<HTMLInputElement>('[data-testid="pane-fork-carry"]')!.click());
  await act(async () => button('갈라내기').click());
  expect(answers()).toEqual([{ id: 7, answer: { carry: true } }, { id: 8, answer: { carry: false } }]);
});

it('discards a worktree hunk once while the first answer is on its way, and accepts the rest of the open files only', async () => {
  const hunk = { oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: [{ op: '+', text: 'a' }] };
  const changes = { base: 'main', added: 1, removed: 0, truncated: false, unchanged: false, hunks: [hunk] };
  let done = (_: unknown) => {};
  call.mockImplementation((method, args) => {
    if (method === 'paneWorktreeReview') return Promise.resolve({ 'a.ts': { handled: 0, total: 1, reviewed: false }, 'b.ts': { handled: 1, total: 1, reviewed: true } });
    if (method === 'paneWorktreeHunks') return Promise.resolve({ changes, hunks: [{ fingerprint: 'f1' }], handled: 0, total: 1 });
    if (args?.action === 'discard') return new Promise((resolve) => { done = resolve; });
    return Promise.resolve(null);
  });
  const acts = () => call.mock.calls.filter(([method]) => method === 'paneWorktreeHunk').map(([, args]) => args);
  await open({ type: 'paneWorktreeChanges', title: '변경', paneId: 'p', files: ['a.ts', 'b.ts'].map((path) => ({ path, status: 'M' })), none: '', pick: '' });
  await key('x');
  await key('x');
  expect(acts()).toEqual([{ id: 'p', path: 'a.ts', action: 'discard', fingerprints: ['f1'], hunk }]);
  await act(async () => done(null));
  await act(async () => document.querySelector<HTMLButtonElement>('[data-testid="worktree-changes-accept-rest"]')!.click());
  expect(acts().at(-1)).toEqual({ id: 'p', action: 'acceptAll', paths: ['a.ts'] });
});

it('keeps a late answer about one file out of the file picked meanwhile', async () => {
  const hunk = { oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: [{ op: '+', text: 'a' }] };
  const changes = { base: 'main', added: 1, removed: 0, truncated: false, unchanged: false, hunks: [hunk] };
  const review = (fingerprint: string) => ({ changes, hunks: [{ fingerprint }], handled: 0, total: 1 });
  let done = (_: unknown) => {};
  call.mockImplementation((method, args) => {
    if (method === 'paneWorktreeHunks') return Promise.resolve(review('of ' + args!.path));
    if (method === 'paneWorktreeHunk') return new Promise((resolve) => { done = resolve; });
    return Promise.resolve(null);
  });
  await open({ type: 'paneWorktreeChanges', title: '변경', paneId: 'p', files: ['a.ts', 'b.ts'].map((path) => ({ path, status: 'M' })), none: '', pick: '' });
  await key('a');
  await act(async () => document.querySelector<HTMLButtonElement>('button[title="b.ts"]')!.click());
  await act(async () => done({ review: review('late'), outcome: { kind: 'refused', refusal: 'conflict' } }));
  expect(document.body.textContent).not.toContain('hunks.refusal.conflict');
  await act(async () => document.querySelector('[role="dialog"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'x', bubbles: true, cancelable: true })));
  expect(call.mock.calls.at(-1)).toEqual(['paneWorktreeHunk', { id: 'p', path: 'b.ts', action: 'discard', fingerprints: ['of b.ts'], hunk }]);
});
