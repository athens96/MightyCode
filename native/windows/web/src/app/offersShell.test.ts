// @vitest-environment jsdom
// MC-524: the sidebar and the input box draw everything in the app, and only what the page can do in the web client.
import { act, createElement, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { Composer } from '../composer/Composer';
import type { ComposerState } from '../composer/types';
import { translator } from '../i18n/locale';
import { StatusBar } from '../shell/Chrome';
import { Sidebar } from '../shell/Sidebar';
import type { ShellModel } from '../shell/types';
import type { AppSnapshot, RunSession } from '../store/models';
import { Store } from '../store/store';
import { ServicesContext, type AppServices } from './context';
import { OffersContext, type Offers } from './offers';

const container = document.createElement('div');
let root: ReturnType<typeof createRoot>;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  root = createRoot(container);
});
afterEach(() => {
  act(() => root.unmount());
  vi.unstubAllGlobals();
});

const only = (methods: string[], off: string[] = []): Offers => ({ has: (method) => methods.includes(method), off: (method) => off.includes(method) });
const find = (id: string) => container.querySelector(`[data-testid="${id}"]`);

async function draw(view: ReactNode, fill: (store: Store) => void, offers?: Offers) {
  const store = new Store();
  fill(store);
  const call = vi.fn((_method: string) => new Promise(() => {}));
  const services = { bridge: { call }, store, t: translator([en]) } as unknown as AppServices;
  await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    offers ? createElement(OffersContext.Provider, { value: offers }, view) : view)));
  return call;
}

const counts = { questions: 0, permissions: 0, errors: 0, running: 0, done: 0, stopped: 0, idle: 0 };
const snapshot = { workspaces: [], sessions: [], theme: 'dark' } as unknown as AppSnapshot;
const shell = {
  version: '1', dialogOpen: false, panes: [], entry: counts, servers: [], setupNeeded: false,
  workspaces: [{ id: 'w', name: 'App', path: '/app', local: true, expanded: true, items: [], counts: counts }],
  status: { machine: 'local', panes: '0', updateHelp: '', setup: false, chipsTitle: '', chipsTooltip: '' },
} as unknown as ShellModel;
const sidebar = (offers?: Offers) => draw(createElement(Sidebar), (store) => {
  store.dispatch({ kind: 'snapshot', snapshot });
  store.dispatch({ kind: 'shell', shell });
}, offers);
const appOnly = ['sidebar-dashboard', 'sidebar-review', 'sidebar-add-workspace', 'sidebar-settings'];

it('draws the whole sidebar in the app', async () => {
  await sidebar();
  for (const id of appOnly) expect(find(id), id).toBeTruthy();
  expect(container.querySelector('.sidebar-workspace-select')!.getAttribute('title')).toContain('/app');
});

it('says how many panes there are and how many run on the 작업 현황 row, not in the status bar (MC-565)', async () => {
  const busy = { ...shell, entry: { ...counts, running: 2, errors: 1 }, status: { ...shell.status, panes: '12개 실행 창' }, panes: [{ ...shell.panes[0], id: 'one', tone: 'run' }, { ...shell.panes[0], id: 'two', tone: 'run' }] } as ShellModel;
  await draw(createElement(Sidebar), (store) => {
    store.dispatch({ kind: 'snapshot', snapshot });
    store.dispatch({ kind: 'shell', shell: busy });
  });
  const row = find('sidebar-dashboard')!;
  expect(row.querySelector('.sidebar-entry-detail')!.textContent).toBe('12개 실행 창 · 2 running');
  // The words say what runs; the badges keep what needs a look.
  expect(row.querySelector('[data-count-tone="run"]')).toBeNull();
  expect(row.querySelector('[data-count-tone="err"]')!.textContent).toBe('1');

  await draw(createElement(StatusBar, { shell: busy, usageOpen: false, setUsageOpen: () => {} }), () => {});
  expect(find('status-bar')!.textContent).not.toContain('실행');
});

it('leaves out of the sidebar what the page cannot do', async () => {
  const call = await sidebar(only(['addMenu'], ['addMenu']));
  for (const id of appOnly) expect(find(id), id).toBeNull();
  expect(container.querySelector('.sidebar-workspace-select')!.getAttribute('title')).toBe('App');
  expect(container.querySelector<HTMLButtonElement>('.sidebar-add')!.disabled).toBe(true);
  // Nothing is asked of a page that has no answer.
  expect(call.mock.calls.map(([method]) => method)).not.toContain('reviewQueue');
});

const pills = {
  provider: 'claude', model: 'Opus', modelTip: '', permission: 'Plan', permissionHelp: '', unlocked: false, showsEffort: true, effort: 'High', effortHelp: '',
  showsFast: false, fast: false, contextPercent: 40,
};
const state = {
  paneId: 'p', kind: 'claude', attachments: [], primary: 'send', primaryEnabled: true, placeholderKey: 'composer.placeholder.idle', queue: { held: [], items: [] }, pills,
} as unknown as ComposerState;
const session = { id: 'p', kind: 'claude', provider: 'claude', draft: 'words', status: 'idle', logs: [] } as unknown as RunSession;
const composer = (offers?: Offers) => draw(createElement(Composer, { session }), (store) => store.dispatch({ kind: 'composer', state }), offers);
const pill = (name: string) => container.querySelector<HTMLButtonElement>(`[data-pill="${name}"]`);
const enter = () => act(() => { container.querySelector('textarea')!.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Enter' })); });

it('draws the whole input box in the app', async () => {
  const call = await composer();
  expect(pill('model')!.disabled).toBe(false);
  expect(pill('permission')!.disabled).toBe(false);
  expect(find('context-ring')?.tagName).toBe('BUTTON');
  expect(container.querySelector(`[aria-label="${en['integrations.open']}"]`)).toBeTruthy();
  expect(container.querySelector('textarea')!.readOnly).toBe(false);
  enter();
  expect(call.mock.calls.map(([method]) => method)).toContain('send');
});

it('holds the words and the pills the page may not change', async () => {
  const call = await composer(only(['send', 'composerMenu'], ['send', 'updateDraft', 'composerMenu']));
  expect(pill('model')!.disabled).toBe(true);
  expect(pill('model')!.textContent).toContain('Opus');
  expect(find('context-ring')).toBeNull();
  expect(container.querySelector('.context-ring')?.getAttribute('role')).toBe('img');
  expect(container.querySelector(`[aria-label="${en['integrations.open']}"]`)).toBeNull();
  expect(container.querySelector('textarea')!.readOnly).toBe(true);
  enter();
  expect(call.mock.calls.map(([method]) => method)).not.toContain('send');
});

it('has no field where nothing can be sent', async () => {
  await composer(only(['composerMenu'], ['composerMenu']));
  expect(container.querySelector('textarea')).toBeNull();
  expect(pill('permission')!.textContent).toContain('Plan');
});
