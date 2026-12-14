// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { devShell, devSnapshot } from '../bridge/devHost';
import { automaticSpeechHeld, isReadingAloud, isDictating, setDictating, setTestSpeechSynthesisDriver, speakAnswer, stopReadAloud } from '../composer/readAloud';
import { translator } from '../i18n/locale';
import { Shell } from '../shell/Shell';
import { dispatchMenu, isMenuPush } from '../shell/menu';
import { macShortcutAction, shortcutAction } from '../shell/shortcuts';
import { applyHostPush } from '../slot/host';
import { emptyState, Store } from '../store/store';
import { toggleModeEvent } from './mode';
import { readPreference, setPreference } from './questionModel';
import { nextJobs, workList } from './work';

let root: Root;
let element: HTMLElement;
const get = (selector: string) => element.querySelector<HTMLElement>(selector);
const click = async (selector: string) => act(async () => { get(selector)!.click(); await vi.dynamicImportSettled(); });
const key = (key: string, init: KeyboardEventInit = {}) => act(async () => {
  window.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }));
  await vi.dynamicImportSettled();
});

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  element = document.createElement('div');
  document.body.append(element);
  root = createRoot(element);
  applyHostPush({ kind: 'host', platform: 'macos', surfaces: { terminal: 'web' }, jarvisBeta: true });
});

afterEach(async () => {
  await act(async () => root.unmount());
  element.remove();
  setPreference('');
  vi.unstubAllGlobals();
  setTestSpeechSynthesisDriver(undefined);
});

async function mount(deferred: { hints?: Promise<void>; select?: Promise<void> } = {}) {
  const snapshot = devSnapshot();
  const shell = devShell(snapshot);
  shell.layout = undefined;
  const store = new Store({ ...emptyState, snapshot, shell });
  const call = vi.fn(async (method: string, _args?: unknown) => {
    if (method === 'selectSession') await deferred.select;
    if (method === 'voiceHints') await deferred.hints;
    if (method === 'voiceStatus') return { nativeAvailable: true };
    if (method === 'voiceStart') return { started: true };
    if (method === 'jarvisFullscreen') return { supported: true, enabled: true };
    if (method === 'jarvisSystem') return { cpuPercent: 75 };
    if (method === 'composerState') return { paneId: 's1', queue: { items: [], held: [] }, attachments: [], pills: { permission: 'Manual' } };
    return null;
  });
  const services = { bridge: { call }, t: translator([en]), store } as unknown as AppServices;
  await act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(Shell))));
  return { store, call, snapshot, shell };
}

it.each(['macos', 'windows'])('keeps the %s code layout usable when the host leaves the beta off', async (platform) => {
  applyHostPush({ kind: 'host', platform, surfaces: { terminal: 'web' }, jarvisBeta: false });
  setPreference('previous selection');
  const { call, store, snapshot } = await mount();
  expect(get('.sidebar-search input')).not.toBeNull();
  expect(get('.status-bar')).not.toBeNull();
  expect(get('.mode-switch')).toBeNull();
  expect(isMenuPush({ kind: 'menu', ...{ action: 'toggleJarvis' } })).toBe(false);
  await act(async () => {
    dispatchMenu({ kind: 'menu', action: 'toggleJarvis' });
    window.dispatchEvent(new Event(toggleModeEvent));
    await vi.dynamicImportSettled();
  });
  const modifier = platform === 'macos' && import.meta.env.MODE === 'tauri' ? { metaKey: true } : { ctrlKey: true };
  const shortcut = new KeyboardEvent('keydown', { key: 'J', code: 'KeyJ', shiftKey: true, ...modifier, cancelable: true });
  await act(async () => { window.dispatchEvent(shortcut); });
  expect(shortcut.defaultPrevented).toBe(false);
  expect(get('.jarvis-layer')).toBeNull();
  expect(get('.shell')?.hasAttribute('inert')).toBe(false);
  expect(automaticSpeechHeld()).toBe(false);
  expect(call.mock.calls.filter(([method]) => method.startsWith('jarvis') || method === 'voiceStart')).toEqual([]);
  expect(store.getState().overlays).toBe(0);
  expect(store.getState().snapshot).toBe(snapshot);
  expect(readPreference()).toBe('previous selection');
  await key('K', { ...modifier, code: 'KeyK' });
  expect(document.activeElement).toBe(get('.sidebar-search input'));
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: { ...snapshot, sidebarCollapsed: true } }));
  expect(get('.shell.collapsed .status-bar')).not.toBeNull();
  expect(get('[data-testid="mode-jarvis-compact"]')).toBeNull();
});

it('keeps the code tree and the active conversation intact and restores focus on return', async () => {
  const { store, call, snapshot } = await mount();
  const shell = get('.shell')!;
  const search = get('.sidebar-search input')!;
  search.focus();
  expect(get('.jarvis')).toBeNull();
  expect(call).not.toHaveBeenCalledWith('jarvisSystem');
  await click('.sidebar [data-testid="mode-jarvis"]');
  expect(get('.jarvis')).not.toBeNull();
  expect(get('.j-cpu')?.textContent).toContain('75%');
  expect(shell.hasAttribute('inert')).toBe(true);
  expect(store.getState().overlays).toBe(1);
  expect(store.getState().snapshot).toBe(snapshot);
  await key('Escape', { isComposing: true });
  expect(get('.jarvis')).not.toBeNull();
  await key('Escape');
  expect(get('.jarvis')).toBeNull();
  expect(get('.shell')).toBe(shell);
  expect(shell.hasAttribute('inert')).toBe(false);
  expect(store.getState().overlays).toBe(0);
  expect(document.activeElement).toBe(search);
  expect(call.mock.calls.filter(([method]) => method === 'jarvisVisible').map(([, args]) => args))
    .toEqual([{ visible: false }, { visible: true }, { visible: false }]);
  expect(call.mock.calls.some(([m]) => ['send', 'jarvisSend', 'voiceStart', 'selectSession', 'updateDraft'].includes(m))).toBe(false);
});

it('returns to the existing code tree when a host omits the beta capability', async () => {
  const { store, call } = await mount();
  const shell = get('.shell');
  await click('.sidebar [data-testid="mode-jarvis"]');
  expect(shell?.hasAttribute('inert')).toBe(true);
  await act(async () => applyHostPush({ kind: 'host', platform: 'macos', surfaces: { terminal: 'web' } }));
  expect(get('.shell')).toBe(shell);
  expect(shell?.hasAttribute('inert')).toBe(false);
  expect(get('.mode-switch')).toBeNull();
  expect(get('.jarvis-layer')).toBeNull();
  expect(automaticSpeechHeld()).toBe(false);
  expect(store.getState().overlays).toBe(0);
  expect(call.mock.calls.filter(([method]) => method === 'jarvisVisible').at(-1)?.[1]).toEqual({ visible: false });
});

it('honours the native menu, modal holds and active dictation before any navigation', async () => {
  const { store, shell, call } = await mount();
  const toggle = () => act(async () => { dispatchMenu({ kind: 'menu', action: 'toggleJarvis' }); await vi.dynamicImportSettled(); });
  await act(async () => { store.dispatch({ kind: 'shell', shell: { ...shell, dialogOpen: true } }); });
  await toggle();
  expect(get('.jarvis')).toBeNull();
  await act(async () => { store.dispatch({ kind: 'shell', shell }); });
  const mic = {};
  setDictating(mic, true);
  await toggle();
  setDictating(mic, false);
  expect(get('.jarvis-mode-notice')).not.toBeNull();
  expect(get('.jarvis')).toBeNull();
  await toggle();
  expect(get('.jarvis')).not.toBeNull();
  await act(async () => setDictating(mic, true));
  await click('.j-work');
  await act(async () => setDictating(mic, false));
  expect(call.mock.calls.some(([m]) => m === 'selectSession')).toBe(false);
  await click('.jarvis [data-testid="mode-code"]');
  expect(get('.jarvis')).toBeNull();
});

it('filters the live activity feed, honours an approval and opens only the requested pane', async () => {
  const { store, call, shell } = await mount();
  await click('.sidebar [data-testid="mode-jarvis"]');
  await click('.j-stats [data-group="working"]');
  expect(element.querySelectorAll('.j-work')).toHaveLength(1);
  expect(get('.j-work strong')?.textContent).toBe('Codex');
  await act(async () => {
    store.dispatch({ kind: 'shell', shell: { ...shell, panes: shell.panes.map(p =>
      p.id === 's2' ? { ...p, waiting: 1, attention: { kind: 'approval', text: '', help: '' } } : p) } });
  });
  expect(element.querySelectorAll('.j-work')).toHaveLength(0);
  await click('.j-stats [data-group="attention"]');
  expect(get('.j-work-state')?.textContent).toBe(en['attention.kind.approval']);
  await click('.j-work');
  expect(get('.jarvis')).toBeNull();
  expect(call).toHaveBeenCalledWith('selectSession', { id: 's2' });
  expect(call.mock.calls.some(([m]) => /approve|permission|stop/i.test(m))).toBe(false);
});

it('never closes a new dashboard when the previous pane finishes loading', async () => {
  let finish!: () => void;
  const { store } = await mount({ select: new Promise<void>(resolve => { finish = resolve; }) });
  await click('.sidebar [data-testid="mode-jarvis"]');
  await click('.j-work');
  expect(get('.jarvis')).toBeNull();
  await act(async () => store.dispatch({ kind: 'choose', paneId: 's1' }));
  await click('.sidebar [data-testid="mode-jarvis"]');
  await act(async () => finish());
  expect(get('.jarvis')).not.toBeNull();
  expect(store.getState().chosen).not.toBe('s2');
});

it('counts each pane once in the feed and briefing, including bells and separate automation approvals', async () => {
  vi.stubGlobal('speechSynthesis', {});
  const speak = vi.fn(() => true);
  setTestSpeechSynthesisDriver({ speak, cancel: () => {} });
  const { store, shell } = await mount();
  await act(async () => store.dispatch({ kind: 'shell', shell: {
    ...shell, automationApprovals: 1,
    panes: shell.panes.map(p => p.id === 's2' ? { ...p, waiting: 2 }
      : { ...p, attention: { kind: 'bell', text: '', help: '' } }),
  } }));
  await click('.sidebar [data-testid="mode-jarvis"]');
  expect(get('[data-group="attention"] strong')?.textContent).toBe('3');
  expect(get('[data-group="working"] strong')?.textContent).toBe('0');
  await click('.j-brief button');
  expect(speak).toHaveBeenCalledWith(
    expect.stringContaining(translator([en])('jarvis.briefing.work', { running: 0, waiting: 3 })),
    expect.any(String), expect.any(Function));
});

it('keeps other panes and briefings silent from microphone preparation through cancellation', async () => {
  vi.stubGlobal('speechSynthesis', {});
  const speak = vi.fn(() => true);
  setTestSpeechSynthesisDriver({ speak, cancel: () => {} });
  let ready!: () => void;
  const { call } = await mount({ hints: new Promise<void>(resolve => { ready = resolve; }) });
  await click('.sidebar [data-testid="mode-jarvis"]');
  await click('[data-testid="jarvis-delegate"]');
  await act(async () => {
    get('[data-testid="jarvis-mic"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
  });
  expect(isDictating()).toBe(true);
  expect(get('.j-brief button')?.hasAttribute('disabled')).toBe(true);
  expect(get('.jarvis-assistant-target select')?.hasAttribute('disabled')).toBe(true);
  expect(get('.jarvis h1')?.textContent).toBe(en['jarvis.phase.preparing']);
  expect(speakAnswer('a hidden answer', 'en', 'another')).toBe(false);
  await act(async () => ready());
  expect(call).toHaveBeenCalledWith('voiceStart', expect.anything());
  expect(speakAnswer('another answer', 'en', 'another')).toBe(false);
  expect(speak).not.toHaveBeenCalled();
  await act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
  expect(get('.jarvis')).not.toBeNull();
  expect(isDictating()).toBe(false);
  await act(async () => {
    expect(speakAnswer('after cancellation', 'en', 'another')).toBe(true);
    stopReadAloud();
  });
});

it('lets the user stop an automatic reading from a code pane without starting a briefing', async () => {
  vi.stubGlobal('speechSynthesis', {});
  const speak = vi.fn(() => true);
  setTestSpeechSynthesisDriver({ speak, cancel: () => {} });
  await mount();
  await click('.sidebar [data-testid="mode-jarvis"]');
  await act(async () => { speakAnswer('Another answer', 'en', 's2'); });
  expect(get('.j-brief button')?.textContent).toContain(en['voice.readAloud.stop']);
  await click('.j-brief button');
  expect(speak).toHaveBeenCalledOnce();
  expect(isReadingAloud()).toBe(false);
});

it('cancels a pending microphone request on Escape, without starting it after a return to Code', async () => {
  let ready!: () => void;
  const { call } = await mount({ hints: new Promise<void>(resolve => { ready = resolve; }) });
  await click('.sidebar [data-testid="mode-jarvis"]');
  await click('[data-testid="jarvis-delegate"]');
  await act(async () => {
    get('[data-testid="jarvis-mic"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
  });
  expect(isDictating()).toBe(true);
  await act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
  expect(get('.jarvis')).not.toBeNull();
  expect(isDictating()).toBe(false);
  await key('Escape');
  expect(get('.jarvis')).toBeNull();
  await act(async () => ready());
  expect(call).not.toHaveBeenCalledWith('voiceStart', expect.anything());
});

it('reads a briefing only on request and stops when the dashboard closes', async () => {
  vi.stubGlobal('speechSynthesis', {});
  const speak = vi.fn(() => true);
  const cancel = vi.fn();
  setTestSpeechSynthesisDriver({ speak, cancel });
  await mount();
  await click('.sidebar [data-testid="mode-jarvis"]');
  expect(speak).not.toHaveBeenCalled();
  await click('.j-brief button');
  expect(speak).toHaveBeenCalledOnce();
  expect(isReadingAloud()).toBe(true);
  await key('Escape');
  expect(isReadingAloud()).toBe(false);
  expect(cancel).toHaveBeenCalled();
});

it('recognises only the intended shortcuts and native menu action', () => {
  const press = { key: 'J', code: 'KeyJ', ctrlKey: false, metaKey: true, shiftKey: true, altKey: false };
  const windows = { ...press, metaKey: false, ctrlKey: true };
  expect(macShortcutAction(press)).toBeNull();
  expect(shortcutAction(windows)).toBeNull();
  expect(macShortcutAction(press, true)).toBe('toggleJarvis');
  expect(macShortcutAction({ ...press, shiftKey: false }, true)).toBeNull();
  expect(shortcutAction(windows, true)).toBe('toggleJarvis');
  expect(isMenuPush({ kind: 'menu', ...{ action: 'toggleJarvis' } })).toBe(true);
});

it('deduplicates waiting work and never turns an expired or paused schedule into an upcoming job', () => {
  const data = devSnapshot();
  const { panes } = devShell(data);
  const second = { ...panes[1]!, waiting: 2 };
  const work = workList([panes[0]!, second, { ...second, id: 'gone' }], data.sessions);
  expect(work.counts).toEqual({ attention: 1, working: 0, recent: 1, all: 2 });
  expect(work.items[0]?.pane.title).toBe('Codex');
  const soon = { id: 'one', handle: 'Ada', nextRun: '2026-12-13T12:00:00Z' };
  const later = { ...soon, id: 'two', nextRun: '2026-12-14T12:00:00Z' };
  expect(nextJobs([later, { ...soon, asleep: true }, soon, { ...soon, nextRun: '2026-01-01' }], Date.parse('2026-12-13'))).toEqual([soon, later]);
});

it('reserves the speaker for Jarvis and cancels a live question on a direct return to Code', async () => {
  const { call } = await mount();
  setTestSpeechSynthesisDriver({ speak: () => true, cancel: () => {} });
  await act(async () => { speakAnswer('Code', 'en', 's2'); });
  expect(isReadingAloud()).toBe(true);
  await click('.sidebar [data-testid="mode-jarvis"]');
  expect(isReadingAloud()).toBe(false);
  expect(automaticSpeechHeld()).toBe(true);
  await click('[data-testid="jarvis-talk"]');
  expect(isDictating()).toBe(true);
  await click('.jarvis [data-testid="mode-code"]');
  expect(get('.jarvis')).toBeNull();
  expect(call).toHaveBeenCalledWith('voiceStop', { paneId: expect.stringMatching(/^:field:jarvis-question-/), cancel: true });
  expect(isDictating()).toBe(false);
  expect(automaticSpeechHeld()).toBe(false);
});
