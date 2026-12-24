// @vitest-environment jsdom
// Putting back what a request changed: only the checked files, and only after the confirmation.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import { RunChangesDialog } from './RunChanges';

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
const items = ['a.ts', 'b.ts'].map((path) => ({ path, action: 'restore', restored: 1, removed: 0 }));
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
