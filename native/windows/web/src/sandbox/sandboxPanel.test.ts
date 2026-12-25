// @vitest-environment jsdom
// The sandbox box: it never turns on where it does not apply, changes the person's folders only on their yes, and keeps a vault
// secret out of sight.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import { SandboxPanel } from './SandboxPanel';
import type { SandboxStatus } from './sandboxModel';

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
const status: SandboxStatus = {
  workspaceId: 'w', name: 'repo', supported: true, available: true, ssh: false, remote: false, enabled: true, limitNetwork: true,
  allowedHosts: ['a.dev'], protectInstructions: true, readOnlyPaths: [], reviewer: false, reviewerAgent: 'claude', reviewerModel: '',
  reviewerAgents: ['claude'], blocked: [],
};
const windows = { approved: false, changes: [], recorded: 2 };
const vault = { entries: [{ name: 'github', hosts: ['api.github.com'], hasSecret: true, placeholder: '', envName: 'E', urlEnvName: 'U' }], max: 9 };
let answers: Record<string, unknown>;
let root: ReturnType<typeof createRoot>;

const open = () => act(async () => root.render(createElement(ServicesContext.Provider,
  { value: { bridge: { call }, store: new Store(), t: (key: string) => key } as unknown as AppServices },
  createElement(SandboxPanel, { open: true, workspaceId: 'w', onClose: () => {} }))));
const find = <T extends HTMLElement = HTMLButtonElement>(id: string) => document.querySelector<T>(`[data-testid="${id}"]`)!;
const press = (id: string) => act(async () => find(id).click());
const type = (id: string, value: string) => act(async () => {
  const field = find<HTMLInputElement>(id);
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')!.set!.call(field, value);
  field.dispatchEvent(new Event('input', { bubbles: true }));
});
const sent = (method: string) => call.mock.calls.filter(([name]) => name === method).map(([, args]) => args);

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  answers = { sandboxGet: status, sandboxSave: status, vaultGet: vault, vaultDelete: { ...vault, entries: [] } };
  call.mockReset().mockImplementation((method) => {
    const answer = answers[method];
    return answer instanceof Error ? Promise.reject(answer) : Promise.resolve(answer ?? null);
  });
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  vi.unstubAllGlobals();
});

it('saves the sandbox off in a workspace it does not apply to', async () => {
  answers.sandboxGet = { ...status, ssh: true };
  await open();
  await press('sandbox-save');
  expect(sent('sandboxSave')).toMatchObject([{ workspaceId: 'w', enabled: false }]);
});

it('asks before it changes folders: the first save approves nothing, the approval does', async () => {
  answers.sandboxGet = { ...status, windows };
  answers.sandboxSave = { ...status, windows, needsApproval: true };
  await open();
  await press('sandbox-save');
  expect(sent('sandboxSave')).toMatchObject([{ approve: false, enabled: true }]);
  await press('sandbox-approve');
  expect(sent('sandboxSave')).toMatchObject([{ approve: false }, { approve: true }]);
});

it('undoes every change only after a second yes', async () => {
  answers.sandboxGet = { ...status, windows };
  await open();
  await press('sandbox-undo-all');
  expect(sent('sandboxUndoAll')).toEqual([]);
  await press('sandbox-undo-all-yes');
  expect(sent('sandboxUndoAll')).toHaveLength(1);
});

it('hides a vault secret while typed and clears it even when saving failed', async () => {
  answers.vaultSave = new Error('keychain locked');
  await open();
  await press('vault-new');
  await type('vault-name', 'linear');
  await type('vault-hosts', 'api.linear.app');
  await type('vault-secret', 's3cret-of-linear');
  expect(find<HTMLInputElement>('vault-secret').type).toBe('password');
  await press('vault-save');
  expect(sent('vaultSave')).toMatchObject([{ name: 'linear', secret: 's3cret-of-linear' }]);
  expect(find('vault-error').textContent).toBe('keychain locked');
  expect(find<HTMLInputElement>('vault-secret').value).toBe('');
});

it('deletes a vault entry only after a second yes', async () => {
  await open();
  await press('vault-delete-github');
  expect(sent('vaultDelete')).toEqual([]);
  await press('vault-delete-yes-github');
  expect(sent('vaultDelete')).toEqual([{ name: 'github' }]);
  expect(find('vault-entry-github')).toBeNull();
});
