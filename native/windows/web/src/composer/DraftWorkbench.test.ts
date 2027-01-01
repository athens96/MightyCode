// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { PaneShownContext } from '../pane/shown';
import type { RunSession } from '../store/models';
import { Store } from '../store/store';
import { Composer } from './Composer';
import { maximumDraft } from './keys';
import type { ComposerState } from './types';

const query = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!;
const editor = () => query<HTMLTextAreaElement>('.composer-input');
const button = (text: string) => Array.from(document.querySelectorAll('button')).find(b => b.textContent?.startsWith(text))!;
const click = async (text: string) => { await act(async () => button(text).click()); };
const input = (field: HTMLTextAreaElement, text: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field, text);
  field.dispatchEvent(new Event('input', { bubbles: true }));
});
let unmount: () => void;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
});
afterEach(() => {
  act(() => unmount());
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

function mount(draft: string) {
  const store = new Store();
  const session = { id: 'a', kind: 'claude', provider: 'claude', workspaceId: 'ws', draft, logs: [], graphRuns: [] } as unknown as RunSession;
  const state = { paneId: 'a', kind: 'claude', attachments: [], primary: 'send', primaryEnabled: true, worktreeAgents: [],
    placeholderKey: 'composer.placeholder.idle', queue: { held: [], items: [] } } as unknown as ComposerState;
  store.dispatch({ kind: 'composer', state });
  store.dispatch({ kind: 'choose', paneId: 'a' });
  const call = vi.fn(async (method: string, _options: unknown) => {
    if (method === 'slashCommands') return { scanned: [{ invocation: 'design', description: 'secret' }] };
    if (method === 'agentContextGet') return { builtinMcpServers: [], externalMcpServers: [
      { provider: 'claude', name: 'figma', target: 'secret' }, { provider: 'codex', name: 'other' },
    ] };
    if (method === 'send') return { state, outcome: 'started', draft: '' };
    return null;
  });
  const services = { store, bridge: { call }, t: translator([en]) } as unknown as AppServices;
  const root = createRoot(document.body.appendChild(document.createElement('div')));
  unmount = () => root.unmount();
  const show = (shown: boolean) => act(() => root.render(
    createElement(ServicesContext.Provider, { value: services },
      createElement(PaneShownContext.Provider, { value: shown }, createElement(Composer, { session }))),
  ));
  show(true);
  return { store, call, show };
}

describe('composer draft workbench', () => {
  it('compares quota layouts, uses configured names only, and waits for an explicit send', async () => {
    const original = '  Quota and remote tasks\n ';
    const { call } = mount(original);
    await click('AI design studio');
    expect(query('.wb-mock').textContent).toContain('72%');
    await click('Quota first');
    expect(document.querySelectorAll('.wb-mock circle')).toHaveLength(6);
    await click('Tasks first');
    await click('Light');
    expect(query('.wb-2').firstChild?.textContent).toContain('Remote tasks');
    const tools = query<HTMLSelectElement>('.wb-tools select');
    expect(tools.textContent).toContain('design');
    expect(tools.textContent).not.toMatch(/secret|other/);
    act(() => {
      tools.value = 'MCP · figma';
      tools.dispatchEvent(new Event('change', { bubbles: true }));
    });
    await click('Apply to draft');
    const text = editor().value;
    expect(text.startsWith(original + '\n\n')).toBe(true);
    expect(text).toContain('Tasks first · Light');
    expect(text).toContain('MCP · figma');
    expect(text).not.toMatch(/72%|secret/);
    expect(call.mock.calls.map(([key]) => key)).toEqual(['slashCommands', 'agentContextGet']);
    await act(async () => query('[data-testid="composer-primary"]').click());
    expect(call).toHaveBeenCalledWith('send', expect.objectContaining({ paneId: 'a', text }));
  });

  it('edits and reorders only intermediate steps, reviews and replaces the last plan', async () => {
    const { call } = mount('One, Two');
    await click('Work plan');
    expect(query<HTMLButtonElement>('[aria-label="Move up"]').disabled).toBe(true);
    act(() => query('[aria-label="Move down"]').click());
    await click('Add step');
    expect(button('Preview plan').disabled).toBe(true);
    input(query('[aria-label="Step 4"]'), 'Three');
    input(query('[aria-label="Scope"]'), 'src only');
    await click('Preview plan');
    expect(query('.wb-columns').textContent).toMatch(/Check target.*Two.*One.*Three.*Verify.*src only/);
    await click('Edit again');
    input(query('[aria-label="Step 3"]'), 'Changed');
    await click('Preview plan');
    await click('Apply to draft');
    expect(editor().value).toContain('2. Two\n3. Changed\n4. Three');
    await click('Work plan');
    act(() => query('[aria-label="Remove step"]').click());
    await click('Preview plan');
    await click('Apply to draft');
    expect(editor().value.match(/Work plan/g)).toHaveLength(1);
    expect(editor().value).toContain('2. Changed\n3. Three');
    expect(call).not.toHaveBeenCalledWith('send', expect.anything());
  });

  it('protects IME, cancel, hidden panes and external draft fills', async () => {
    const { show, store } = mount('');
    input(editor(), ko['composer.studio.title']);
    act(() => { editor().dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true })); });
    expect(button('Work plan').disabled).toBe(true);
    act(() => { editor().dispatchEvent(new CompositionEvent('compositionend', { bubbles: true })); });
    await click('AI design studio');
    expect(query('.wb-generic').textContent).toContain(ko['composer.studio.title']);
    await click('Cancel');
    expect(editor().value).toBe(ko['composer.studio.title']);
    await click('Work plan');
    act(() => store.dispatch({ kind: 'choose', paneId: 'b' }));
    expect(button('Preview plan').disabled).toBe(true);
    show(false);
    show(true);
    expect(query('.wb-dialog')).toBeNull();
    act(() => store.dispatch({ kind: 'choose', paneId: 'a' }));
    await click('AI design studio');
    act(() => store.dispatch({ kind: 'fill', paneId: 'a', text: 'new draft', quiet: true }));
    expect(button('Apply to draft').disabled).toBe(true);
    await click('Cancel');
    expect(editor().value).toBe('new draft');
  });

  it('keeps composition Enter in the plan and cancels unsaved changes', async () => {
    const { call } = mount('Keep this');
    await click('Work plan');
    const field = query<HTMLTextAreaElement>('[aria-label="Step 2"]');
    act(() => { field.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true })); });
    input(field, ko['composer.sequence.title']);
    act(() => { field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', isComposing: true, bubbles: true })); });
    expect(button('Preview plan').disabled).toBe(true);
    act(() => { field.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true })); });
    await click('Preview plan');
    expect(query('.wb-columns').textContent).toContain(ko['composer.sequence.title']);
    await click('Cancel');
    expect(editor().value).toBe('Keep this');
    expect(call).not.toHaveBeenCalled();
  });

  it('opens only the current workspace settings without submitting the design', async () => {
    const { call } = mount('Search, results');
    const open = vi.fn();
    window.addEventListener('mighty:open-agent-context', open, { once: true });
    await click('AI design studio');
    await click('List');
    expect(query('.wb-generic').textContent).toContain('results');
    await click('Close and open MCP settings');
    expect(open.mock.calls[0]?.[0].detail).toEqual({ workspaceId: 'ws', paneId: 'a' });
    expect(editor().value).toBe('Search, results');
    expect(query('.wb-dialog')).toBeNull();
    expect(call.mock.calls.map(([key]) => key)).toEqual(['slashCommands', 'agentContextGet']);
  });

  it('refuses a partial insertion at the draft limit', async () => {
    const original = 'x'.repeat(maximumDraft);
    mount(original);
    await click('AI design studio');
    expect(button('Apply to draft').disabled).toBe(true);
    await click('Cancel');
    expect(editor().value).toBe(original);
  });
});
