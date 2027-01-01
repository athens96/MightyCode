// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { OffersContext, type Offers } from '../app/offers';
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

function mount(draft: string, offers?: Offers) {
  const store = new Store();
  const session = { id: 'a', kind: 'claude', provider: 'claude', workspaceId: 'ws', draft, logs: [], graphRuns: [] } as unknown as RunSession;
  const state = { paneId: 'a', kind: 'claude', attachments: [], attachmentsAllowed: true, primary: 'send', primaryEnabled: true, worktreeAgents: [],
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
  const show = (shown: boolean, current = session) => act(() => root.render(
    createElement(ServicesContext.Provider, { value: services },
      createElement(OffersContext.Provider, { value: offers ?? { has: () => true, off: () => false } },
        createElement(PaneShownContext.Provider, { value: shown }, createElement(Composer, { key: current.id, session: current })))),

  ));
  show(true);
  const switchTo = (id: string, text: string) => {
    act(() => {
      store.dispatch({ kind: 'composer', state: { ...state, paneId: id } });
      store.dispatch({ kind: 'choose', paneId: id });
    });
    show(true, { ...session, id, draft: text });
  };
  return { store, call, show, switchTo };
}

describe('composer draft workbench', () => {
  it('keeps both buttons in the toolbar, off and with a hint, while the draft is empty', () => {
    mount('');
    const card = query('.composer-card');
    const rows = () => Array.from(card.children).map(row => row.className);
    const entries = () => ['studio', 'sequence'].map(key => query<HTMLButtonElement>(`.composer-toolbar [data-testid="composer-${key}"]`));
    const before = { rows: rows(), entries: entries() };
    const hints = ['AI design studio · Write a request first', 'Work plan · Write a request first'];
    const expectOff = () => {
      expect(entries().map(b => b.disabled)).toEqual([true, true]);
      expect(entries().map(b => b.title)).toEqual(hints);
      // The words around a disabled button show its tooltip: the button itself takes no pointer.
      expect(entries().map(b => b.parentElement!.title)).toEqual(hints);
    };
    expectOff();
    input(editor(), 'a');
    expect(entries()).toEqual(before.entries);
    expect(entries().map(b => b.disabled)).toEqual([false, false]);
    expect(entries().map(b => b.title)).toEqual(['AI design studio', 'Work plan']);
    expect(rows()).toEqual(before.rows);
    for (const text of [' \n', '']) {
      input(editor(), text);
      expectOff();
      expect(rows()).toEqual(before.rows);
    }
    expect(entries().map(b => b.getAttribute('aria-label'))).toEqual(['AI design studio', 'Work plan']);
  });

  it('closes the dialog when the draft is emptied from outside', async () => {
    const { store } = mount('One, Two');
    await click('Work plan');
    act(() => store.dispatch({ kind: 'fill', paneId: 'a', text: '', quiet: true }));
    expect(query('.wb-dialog')).toBeNull();
    input(editor(), 'Three');
    expect(query('.wb-dialog')).toBeNull();
  });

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
    expect(call.mock.calls.map(([key]) => key)).toEqual(['slashCommands', 'agentContextGet', 'updateDraft']);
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

  it.each([
    ['Render 1,000 rows without jank, then 2,500,000', ['Render 1,000 rows without jank', '2,500,000']],
    ['Add 1.5 px. Keep 10. 20 rows stay', ['Add 1.5 px', 'Keep 10', '20 rows stay']],
    ['行を1，000件，列を１，０００件。余白は1。5倍。確認', ['行を1，000件', '列を１，０００件', '余白は1。5倍', '確認']],
    ['Steps 1, 2,, 3; v2,last,4 and 5\n6', ['Steps 1', '2', '3', 'v2', 'last', '4', '5', '6']],
    ['5개, 1、2', ['5개', '1', '2']],
  ])('splits %j into its clauses and never inside a number', async (draft, steps) => {
    mount(draft);
    await click('Work plan');
    expect(Array.from(document.querySelectorAll<HTMLTextAreaElement>('.wb-step textarea'), field => field.value)).toEqual(steps);
    await click('Cancel');
  });

  it('protects IME, cancel, hidden panes and external draft fills', async () => {
    const { show, store } = mount('');
    input(editor(), ko['composer.studio.title']);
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

  describe('while the last syllable is still composed', () => {
    const fire = (type: string, target: HTMLElement = editor()) => act(() => { target.dispatchEvent(new CompositionEvent(type, { bubbles: true })); });
    const turn = () => act(async () => { await new Promise(done => setTimeout(done)); });
    const studio = () => query<HTMLButtonElement>('[data-testid="composer-studio"]');
    /** Types 디자 and leaves 인 in composition, as the editor shows it: the value has the syllable from its first letter. */
    const compose = () => {
      input(editor(), '디자');
      act(() => editor().focus());
      fire('compositionstart');
      for (const text of ['디자ㅇ', '디자이', '디자인']) input(editor(), text);
    };
    const expectOpened = (text: string) => {
      expect(query('.wb-request').textContent).toBe(text);
      expect(query('.wb-dialog [role="alert"]')).toBeNull();
      expect(button('Apply to draft').disabled).toBe(false);
    };

    it('leaves both buttons on through every composition', () => {
      mount('');
      const seen: boolean[] = [];
      const watch = new MutationObserver(() => seen.push(studio().disabled));
      compose();
      watch.observe(query('.wb-entry'), { attributes: true, subtree: true });
      fire('compositionend');
      compose();
      fire('compositionend');
      expect(watch.takeRecords()).toEqual([]);
      expect(seen).toEqual([]);
      expect(studio().disabled).toBe(false);
      expect(studio().title).toBe('AI design studio');
    });

    // What a press does before its click, by engine: the focus leaves the editor and the composition is committed.
    it.each<[string, () => void | Promise<void>]>([
      ['the end, then the blur (Chromium)', () => { fire('compositionend'); act(() => editor().blur()); }],
      ['the text taken out and put back, the end, the blur', () => { input(editor(), '디자'); input(editor(), '디자인'); fire('compositionend'); act(() => editor().blur()); }],
      ['the blur, then the end', () => { act(() => editor().blur()); fire('compositionend'); }],
      ['the blur, and the end told to another element (WebKit)', async () => { act(() => editor().blur()); fire('compositionend', document.body); await turn(); }],
      ['neither: a click that moves no focus', () => {}],
    ])('opens on one click with the whole text: %s', async (_, press) => {
      const { call } = mount('');
      compose();
      await press();
      act(() => studio().click());
      await turn();
      expectOpened('디자인');
      expect(document.activeElement).not.toBe(editor());
      await click('Apply to draft');
      expect(editor().value.split('\n\n')[0]).toBe('디자인');
      expect(editor().value.split('\n\n')).toHaveLength(2);
      expect(call).toHaveBeenCalledWith('updateDraft', { paneId: 'a', text: editor().value });
      // The composition is over for the next one too.
      await click('Work plan');
      expect(query('.wb-dialog')).not.toBeNull();
    });

    it('waits for a composition the click does not end, and takes the text it ends with', async () => {
      mount('');
      compose();
      // An editor that goes on composing for a moment after it lost the focus.
      const blur = vi.spyOn(editor(), 'blur').mockImplementation(() => {});
      act(() => studio().click());
      expect(query('.wb-dialog')).toBeNull();
      input(editor(), '디자인실');
      fire('compositionend');
      blur.mockRestore();
      expectOpened('디자인실');
    });

    it('opens nothing for a composition that ends in no words, and applies nothing over one begun behind the dialog', async () => {
      const { call } = mount('');
      compose();
      act(() => studio().click());
      input(editor(), '');
      await turn();
      expect(query('.wb-dialog')).toBeNull();
      input(editor(), '디자인');
      await turn();
      expect(query('.wb-dialog')).toBeNull();
      await click('AI design studio');
      fire('compositionstart');
      expect(button('Apply to draft').disabled).toBe(true);
      await click('Apply to draft');
      expect(query('.wb-dialog')).not.toBeNull();
      expect(editor().value).toBe('디자인');
      expect(call).not.toHaveBeenCalledWith('updateDraft', expect.objectContaining({ text: expect.stringContaining('\n\n') }));
    });

    it('lets a step of the plan go on when its composition ended unheard', async () => {
      mount('One, Two');
      await click('Work plan');
      const field = query<HTMLTextAreaElement>('[aria-label="Step 2"]');
      act(() => field.focus());
      fire('compositionstart', field);
      input(field, '하나');
      expect(button('Preview plan').disabled).toBe(true);
      act(() => field.blur());
      await turn();
      await click('Preview plan');
      await click('Apply to draft');
      expect(editor().value).toContain('2. 하나\n3. Two');
    });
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
    expect(open.mock.calls[0]?.[0].detail).toEqual({ workspaceId: 'ws', paneId: 'a', tab: 'mcp' });
    expect(editor().value).toBe('Search, results');
    expect(query('.wb-dialog')).toBeNull();
    expect(call.mock.calls.map(([key]) => key)).toEqual(['slashCommands', 'agentContextGet']);
  });

  it.each([true, false])('keeps both selections across tab changes and removes them independently (studio first %s)', async studioFirst => {
    const original = '  Make a widget\n';
    const { show, call } = mount(original);
    const design = async () => {
      await click('AI design studio');
      expect(query('.wb-mock').textContent).toContain('Folder access');
      await click('Tasks first');
      await click('Light');
      const tools = query<HTMLSelectElement>('.wb-tools select');
      act(() => {
        tools.value = 'MCP · figma';
        tools.dispatchEvent(new Event('change', { bubbles: true }));
      });
      await click('Apply to draft');
    };
    const plan = async () => {
      await click('Work plan');
      input(query('[aria-label="Scope"]'), 'Widget only');
      await click('Preview plan');
      await click('Apply to draft');
    };
    await (studioFirst ? design() : plan());
    await (studioFirst ? plan() : design());
    show(false);
    show(true);
    const first = editor().value;
    expect(first.startsWith(original)).toBe(true);
    expect(first).not.toMatch(/Folder access|72%|Mobile check/);
    await click('AI design studio');
    expect(query('.wb-request').textContent).toBe(original);
    expect(button('Tasks first').getAttribute('aria-pressed')).toBe('true');
    expect(button('Light').getAttribute('aria-pressed')).toBe('true');
    expect(query<HTMLSelectElement>('.wb-tools select').value).toBe('MCP · figma');
    await click('Balanced');
    await click('Cancel');
    expect(editor().value).toBe(first);
    await click('AI design studio');
    await click('Balanced');
    await click('Dark');
    await click('Apply to draft');
    await click('Work plan');
    expect(query<HTMLTextAreaElement>('[aria-label="Scope"]').value).toBe('Widget only');
    input(query('[aria-label="Scope"]'), 'New scope');
    await click('Preview plan');
    await click('Apply to draft');
    expect(editor().value).toContain('Balanced · Dark');
    expect(editor().value).toContain('New scope');
    expect(editor().value).not.toMatch(/Tasks first|Widget only/);
    expect(editor().value.match(/Work plan/g)).toHaveLength(1);
    expect(editor().value.match(/MCP · figma/g)).toHaveLength(1);
    await click('AI design studio');
    await click('Remove layout');
    expect(editor().value).not.toMatch(/Balanced|figma/);
    expect(editor().value).toContain('New scope');
    await click('Work plan');
    await click('Remove plan');
    expect(editor().value).toBe(original);
    expect(call).not.toHaveBeenCalledWith('send', expect.anything());
  });

  it('does not infer selections from matching words in another pane or from an edited draft', async () => {
    const { switchTo } = mount('Widget');
    await click('AI design studio');
    await click('Tasks first');
    await click('Apply to draft');
    const saved = editor().value;
    switchTo('b', saved);
    await click('AI design studio');
    expect(button('Remove layout')).toBeUndefined();
    await click('Cancel');
    switchTo('a', saved);
    await click('AI design studio');
    expect(button('Remove layout')).toBeDefined();
    await click('Cancel');
    input(editor(), saved + ' user edit');
    await click('AI design studio');
    expect(button('Remove layout')).toBeUndefined();
    expect(query('.wb-request').textContent).toBe(saved + ' user edit');
    await click('Cancel');
    expect(editor().value).toBe(saved + ' user edit');
  });

  it.each(['Work plan', 'AI design studio'])('isolates file drops, paste and keyboard events in %s', async title => {
    const { call } = mount('Keep this');
    await click(title);
    const field = query('.wb-step textarea') ?? query('.wb-mock');
    const files = [new File(['hello'], 'sample.txt')];
    const fileEvent = (type: string) => Object.assign(new Event(type, { bubbles: true, cancelable: true }), {
      dataTransfer: { types: ['Files'], files }, clipboardData: { files },
    });
    for (const type of ['dragenter', 'dragover', 'drop', 'paste']) {
      const event = fileEvent(type);
      await act(async () => { field.dispatchEvent(event); });
      expect(event.defaultPrevented).toBe(true);
      expect(query('.composer-card.dropping')).toBeNull();
    }
    const paste = Object.assign(new Event('paste', { bubbles: true, cancelable: true }), { clipboardData: { files: [] } });
    const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
    act(() => {
      field.dispatchEvent(paste);
      field.dispatchEvent(enter);
    });
    expect(paste.defaultPrevented).toBe(false);
    expect(enter.defaultPrevented).toBe(false);
    act(() => { field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(query('.wb-dialog')).toBeNull();
    expect(editor().value).toBe('Keep this');
    expect(query('.composer-chip')).toBeNull();
    expect(call).not.toHaveBeenCalledWith('addAttachments', expect.anything());
    expect(call).not.toHaveBeenCalledWith('send', expect.anything());
  });

  it('works with web-only permissions and never requests desktop tools', async () => {
    const { call } = mount('Quota', { has: method => ['updateDraft', 'send', 'composerMenu'].includes(method), off: () => false });
    await click('AI design studio');
    expect(query('.wb-tools')).toBeNull();
    await click('Apply to draft');
    expect(call.mock.calls).toEqual([['updateDraft', { paneId: 'a', text: editor().value }]]);
    await click('Work plan');
    await click('Cancel');
    expect(call).toHaveBeenCalledTimes(1);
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
