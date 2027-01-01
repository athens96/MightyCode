// @vitest-environment jsdom
// MC-631: the address, command and arguments of an MCP server being added are covered, and shown only while their own eye is pressed.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { AgentContextPanel } from './AgentContextPanel';

const find = <T extends HTMLElement = HTMLInputElement>(id: string) => document.querySelector<T>(`[data-testid="${id}"]`)!;
const press = async (id: string) => { await act(async () => find<HTMLButtonElement>(id).click()); };
const write = (id: string, text: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(find(id), text);
  find(id).dispatchEvent(new Event('input', { bubbles: true }));
});
const types = (...names: string[]) => names.map((name) => find('mcp-field-' + name).type);

let unmount: () => void;
beforeEach(() => vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true));
afterEach(() => {
  act(() => unmount());
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

async function mount() {
  const files = [{ provider: 'claude', name: 'CLAUDE.md', exists: false, text: '', byteLen: 0 }];
  const call = vi.fn(async (_method: string, _args?: unknown): Promise<unknown> => ({ files }));
  const services = { bridge: { call }, t: translator([ko]), store: new Store() } as unknown as AppServices;
  const root = createRoot(document.body.appendChild(document.createElement('div')));
  unmount = () => root.unmount();
  const show = (open: boolean) => act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(AgentContextPanel, { open, workspaceId: 'w', paneId: 'p', initialTab: 'mcp', onClose: () => {} }))));
  await show(true);
  return { call, show };
}

it('covers each field until its own eye is pressed', async () => {
  await mount();
  const label = ko['agentContext.field.url'];
  const eye = find<HTMLButtonElement>('mcp-field-url-eye');
  expect([types('url'), eye.getAttribute('aria-pressed'), eye.title]).toEqual([['password'], 'false', ko['settings.remote.showKeyButton']]);
  expect(find('mcp-field-url').autocomplete).toBe('new-password');
  write('mcp-field-url', 'https://example.com/mcp?key=1');
  await press('mcp-field-url-eye');
  const field = find('mcp-field-url');
  expect([field.type, field.value, field.autocomplete, field.getAttribute('spellcheck')]).toEqual(['text', 'https://example.com/mcp?key=1', 'off', 'false']);
  expect([eye.getAttribute('aria-pressed'), eye.title]).toEqual(['true', ko['settings.remote.hideKeyButton']]);
  expect(eye.getAttribute('aria-label')).toContain(label);
  await press('mcp-field-url-eye');
  expect(types('url')).toEqual(['password']);

  await press('mcp-transport-stdio');
  await press('mcp-field-args-eye');
  expect(types('command', 'args')).toEqual(['password', 'text']);
});

it('covers the fields again after the transport changes, the panel closes or the server is registered', async () => {
  const { call, show } = await mount();
  write('mcp-field-url', 'https://example.com/mcp');
  await press('mcp-field-url-eye');
  await press('mcp-transport-stdio');
  expect(types('command', 'args')).toEqual(['password', 'password']);
  await press('mcp-field-command-eye');
  await press('mcp-transport-http');
  expect(types('url')).toEqual(['password']);

  await press('mcp-field-url-eye');
  await show(false);
  await show(true);
  expect(types('url')).toEqual(['password']);

  write('mcp-field-name', 'docs');
  await press('mcp-field-url-eye');
  call.mockRejectedValueOnce(new Error('refused'));
  await press('mcp-register-submit');
  expect([types('url'), find('mcp-field-url').value]).toEqual([['text'], 'https://example.com/mcp']);
  await press('mcp-register-submit');
  expect(call).toHaveBeenLastCalledWith('agentContextMcpUpsert', expect.objectContaining({ name: 'docs', url: 'https://example.com/mcp' }));
  expect([types('url'), find('mcp-field-url').value]).toEqual([['password'], '']);
});
