// @vitest-environment jsdom
// Putting back what a request changed: only the checked files, and only after the confirmation; one hunk at a time, of the file on screen.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import { RunChangesDialog } from './RunChanges';

// The diff renderer draws in a browser only.
vi.mock('../panes/files/DiffView', () => ({ DiffView: () => null }));

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
const items = ['a.ts', 'b.ts'].map((path) => ({ path, action: 'restore', restored: 1, removed: 0, hunks: 1, handled: 0 }));
let root: ReturnType<typeof createRoot>;

const find = (id: string) => document.querySelector<HTMLButtonElement>(`[data-testid="${id}"]`)!;
const press = (id: string) => act(async () => find(id).click());
const reverts = () => call.mock.calls.filter(([method]) => method === 'runChangesRevert').map(([, args]) => args);

beforeEach(async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  document.body.append(host);
  call.mockReset().mockImplementation((method) => Promise.resolve(
    method === 'runChanges' ? { root: '/repo', items }
      : method === 'runChangesRevert' ? { items: [items[0]], outcomes: [{ path: 'b.ts', kind: 'reverted' }] } : null));
  root = createRoot(host);
  await act(async () => root.render(createElement(ServicesContext.Provider,
    { value: { bridge: { call }, store: new Store(), t: (key: string) => key } as unknown as AppServices },
    createElement(RunChangesDialog, { paneId: 'p', runId: 'r', onClose: () => {} }))));
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

it('puts back the checked files only, once the person confirmed', async () => {
  expect(find('run-changes-revert').disabled).toBe(true);
  await act(async () => document.querySelector<HTMLInputElement>('input[aria-label="b.ts"]')!.click());
  await press('run-changes-revert');
  expect(reverts()).toEqual([]);
  await act(async () => document.querySelector<HTMLButtonElement>('[data-testid="run-changes-confirm"] [data-autofocus]')!.click());
  expect(find('run-changes-confirm')).toBeNull();
  expect(reverts()).toEqual([]);
  await press('run-changes-revert');
  await press('run-changes-confirm-revert');
  expect(reverts()).toEqual([{ paneId: 'p', runId: 'r', paths: ['b.ts'] }]);
  expect(find('run-changes-row-b.ts')).toBeNull();
});

it('keeps a late answer about one file out of the file picked meanwhile', async () => {
  const hunk = { oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: [{ op: '+', text: 'a' }] };
  const changes = { base: 'main', added: 1, removed: 0, truncated: false, unchanged: false, hunks: [hunk] };
  const review = (fingerprint: string) => ({ changes, hunks: [{ fingerprint }], handled: 0, total: 1 });
  let done = (_: unknown) => {};
  call.mockImplementation((method, args) => {
    if (method === 'runChangesHunks') return Promise.resolve(review('of ' + args!.path));
    if (method === 'runChangesHunk') return new Promise((resolve) => { done = resolve; });
    return Promise.resolve(null);
  });
  const row = (path: string) => find('run-changes-row-' + path);
  const key = (name: string) => act(async () => { row('a.ts').dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true })); });
  const pick = (path: string) => act(async () => { (row(path).querySelector<HTMLElement>('button') ?? row(path)).click(); });
  await pick('b.ts');
  await pick('a.ts');
  await key('a');
  await pick('b.ts');
  await act(async () => done({ review: review('late'), outcome: { kind: 'refused', refusal: 'conflict' }, items }));
  expect(document.body.textContent).not.toContain('hunks.refusal.conflict');
  await key('x');
  expect(call.mock.calls.at(-1)).toEqual(['runChangesHunk', { paneId: 'p', runId: 'r', path: 'b.ts', action: 'discard', fingerprints: ['of b.ts'], hunk }]);
});

it('taking all that is left also shows the file picked meanwhile as taken (MC-548)', async () => {
  const hunk = { oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines: [{ op: '+', text: 'a' }] };
  const changes = { base: 'main', added: 1, removed: 0, truncated: false, unchanged: false, hunks: [hunk] };
  let taken = false;
  const review = (p: string) => ({ changes, hunks: [{ fingerprint: 'of ' + p, ...(taken ? { decision: 'accepted' } : {}) }], handled: taken ? 1 : 0, total: 1 });
  let done = () => {};
  call.mockImplementation((method, args) => {
    if (method === 'runChangesHunks') return Promise.resolve(review(String(args!.path)));
    if (method === 'runChangesHunk' && args!.action === 'acceptAll') return new Promise((resolve) => { done = () => { taken = true; resolve({ review: review(String(args!.path)), items: items.map((x) => ({ ...x, handled: 1, reviewed: true })) }); }; });
    return Promise.resolve(null);
  });
  const row = (path: string) => find('run-changes-row-' + path);
  const pick = (path: string) => act(async () => { (row(path).querySelector<HTMLElement>('button') ?? row(path)).click(); });
  await pick('b.ts'); await pick('a.ts');
  await press('run-changes-accept-rest');
  await pick('b.ts');
  await act(async () => done());
  const before = call.mock.calls.length;
  await act(async () => { row('b.ts').dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true, cancelable: true })); });
  expect(call.mock.calls.length).toBe(before);
});
