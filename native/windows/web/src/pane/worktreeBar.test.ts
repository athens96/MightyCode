// @vitest-environment jsdom
// The worktree bar's buttons: each sends its own action (merge, discard, …), and none while the host is still doing one.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { devSnapshot } from '../bridge/devHost';
import { ServicesContext, type AppServices } from '../app/context';
import { MenuHost } from '../shell/parts';
import type { RunSession } from '../store/models';
import { Store } from '../store/store';
import { worktreeBar, type WorktreeStatus } from './worktree';
import { WorktreeBar } from './WorktreeBar';

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
const t = (key: string) => key;
const status: WorktreeStatus = { ahead: 2, behind: 0, changed: 0, known: true, busy: false, conflict: false, canUndo: false };
const session = {
  ...devSnapshot().sessions[0]!, id: 'p',
  paneWorktree: { branch: 'agent/p', baseBranch: 'main', worktreePath: '/tmp/wt', port: 41010 },
} as RunSession;
let root: ReturnType<typeof createRoot>;

const draw = (pane = session) => act(async () => root.render(createElement(ServicesContext.Provider,
  { value: { bridge: { call }, store: new Store(), t } as unknown as AppServices },
  createElement(MenuHost, null, createElement(WorktreeBar, { session: pane })))));
const find = (id: string) => host.querySelector<HTMLButtonElement>(`[data-testid="${id}"]`)!;
const actions = () => call.mock.calls.filter(([method]) => method === 'paneWorktreeAction').map(([, args]) => args);

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  document.body.append(host);
  call.mockReset().mockImplementation((method) => Promise.resolve(method === 'paneWorktreeStatus' ? status : null));
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

it('merges once: the button waits until the host is done', async () => {
  await draw();
  let done = (_: unknown) => {};
  call.mockImplementation((method) => (method === 'paneWorktreeStatus' ? Promise.resolve(status) : new Promise((resolve) => { done = resolve; })));
  await act(async () => find('pane-worktree-merge').click());
  expect(find('pane-worktree-merge').disabled).toBe(true);
  await act(async () => find('pane-worktree-merge').click());
  expect(actions()).toEqual([{ id: 'p', action: 'merge' }]);
  await act(async () => done(null));
  expect(find('pane-worktree-merge').disabled).toBe(false);
});

it('sends the action of the menu row that was pressed', async () => {
  await draw();
  const rows = worktreeBar(session.paneWorktree!, status, t).menu;
  expect(rows.map((row) => row.action)).toContain('discard');
  for (const row of rows) {
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="paneWorktree.bar.more"]')!.click());
    await act(async () => [...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find((item) => item.textContent === row.label)!.click());
  }
  expect(actions().map((args) => args!.action)).toEqual(rows.map((row) => row.action));
});

it('opens a linked task only at a web address', async () => {
  const linked = (url: string) => ({ ...session, linkedTask: { source: 'github', key: '#1', title: 't', url } }) as RunSession;
  await draw(linked('file:///etc/passwd'));
  await act(async () => find('pane-worktree-linked-task').click());
  expect(call.mock.calls.filter(([method]) => method === 'openUrl')).toEqual([]);
  await draw(linked('https://github.com/a/b/issues/1'));
  await act(async () => find('pane-worktree-linked-task').click());
  expect(call).toHaveBeenCalledWith('openUrl', { url: 'https://github.com/a/b/issues/1' });
});
