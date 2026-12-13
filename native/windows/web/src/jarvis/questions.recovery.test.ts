// @vitest-environment jsdom
import { StrictMode, act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { devShell, devSnapshot } from '../bridge/devHost';
import { isDictating, isReadingAloud, setTestSpeechSynthesisDriver } from '../composer/readAloud';
import { HANDS_FREE_SILENCE_MS } from '../composer/voiceModel';
import { translator } from '../i18n/locale';
import { dispatchPanePush } from '../panes/channel';
import { applyHostPush } from '../slot/host';
import { emptyState, Store } from '../store/store';
import { Questions } from './Questions';
import { targetPreference } from './questionModel';

let root: Root;
let container: HTMLElement;
const talk = '[data-testid="jarvis-talk"]';
const get = (selector: string) => container.querySelector<HTMLElement>(selector);
const input = () => container.querySelector('textarea')!;
const target = () => container.querySelector('select')!;
const click = (selector: string) => act(async () => get(selector)!.click());
const select = (id: string) => act(async () => {
  target().value = id;
  target().dispatchEvent(new Event('change', { bubbles: true }));
});
const key = (key: string, options: KeyboardEventInit = {}) => act(async () => {
  input().dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...options }));
});
async function send(text: string) {
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input(), text);
    input().dispatchEvent(new Event('input', { bubbles: true }));
  });
  await key('Enter');
}
const push = (paneId: string, state: 'partial' | 'result' | 'error' | 'permissionDenied', text?: string) => act(async () => {
  dispatchPanePush({ kind: 'voice', paneId, state, text });
});

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('speechSynthesis', {});
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  const saved = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => saved.get(k), setItem: (k: string, v: string) => saved.set(k, v),
    removeItem: (k: string) => saved.delete(k),
  });
  document.documentElement.lang = 'ko';
  applyHostPush({ kind: 'host', platform: 'macos', surfaces: { terminal: 'web' } });
  container = document.createElement('div');
  document.body.append(container);
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  setTestSpeechSynthesisDriver(undefined);
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function mount(opts: { empty?: boolean; muted?: boolean; voiceLanguage?: string; engine?: string; noNative?: boolean; ai?: Promise<unknown>; hints?: Promise<unknown> } = {}) {
  const snapshot = devSnapshot();
  snapshot.voiceEnabled = !opts.muted;
  snapshot.voiceLanguage = opts.voiceLanguage || 'ko-KR';
  snapshot.voiceEngine = opts.engine;
  snapshot.voiceHandsFree = false;
  snapshot.sessions = opts.empty ? [] : snapshot.sessions.map(s => s.id === 's2'
    ? { ...s, provider: 'codex', model: 'test', draft: 'keep', resumeId: 'private-resume-id', status: 'running' }
    : { ...s, provider: 'claude', bot: { handle: 'Atlas' } });
  const store = new Store({ ...emptyState, snapshot, shell: devShell(snapshot) });
  const call = vi.fn(async (method: string, _args?: Record<string, unknown>) => {
    if (method === 'voiceHints') return opts.hints;
    if (method === 'voiceStatus') return { nativeAvailable: !opts.noNative };
    if (method === 'voiceStart') return { started: true };
    if (method === 'jarvisNowPlaying') return {
      supported: true, playing: true, title: '쿠팡플레이', elapsedSeconds: 60, durationSeconds: 300,
    };
    if (method === 'jarvisAsk') return opts.ai || { answer: '**바다**는 푸릅니다.' };
    return null;
  });
  const calls = (method: string) => call.mock.calls.filter(([name]) => name === method).map(([, args]) => args!);
  const field = () => String(calls('voiceStart').at(-1)?.paneId);
  const speak = vi.fn((_text: string, _lang: string, _end: () => void) => true);
  const cancel = vi.fn();
  setTestSpeechSynthesisDriver({ speak, cancel });
  const services = { store, bridge: { call }, t: translator([ko]) } as unknown as AppServices;
  const delegate = vi.fn();
  const render = (blocked = false) => act(async () => root.render(createElement(StrictMode, null, createElement(
    ServicesContext.Provider, { value: services }, createElement(Questions, { blocked, running: 0, waiting: 0, delegate }),
  ))));
  await render();
  return { store, snapshot, call, calls, field, speak, cancel, render, delegate };
}


it('a spoken question kept for the provider choice vanishes when the saved provider is gone', async () => {
  // The previously chosen pane no longer exists (closed, model changed or sandboxed): the picker says "lost".
  localStorage.setItem(targetPreference, JSON.stringify({ paneId: 'closed-pane', provider: 'codex' }));
  const { calls, field } = await mount();
  expect(target().value).toBe('');
  await click(talk);
  await push(field(), 'result', '바다는 왜 파랄까?');
  expect(get('[role="alert"]')!.textContent).toBe(ko['jarvis.ask.error.choose']);
  expect(input().value).toBe('바다는 왜 파랄까?');
  await select('s2');
  expect(calls('jarvisAsk')).toHaveLength(0);
  expect(input().value).toBe('바다는 왜 파랄까?');
});

it('typed text in the lost state disappears after picking a provider', async () => {
  localStorage.setItem(targetPreference, JSON.stringify({ paneId: 'closed-pane', provider: 'codex' }));
  await mount();
  await send('바다는 왜 파랄까?');
  expect(get('[role="alert"]')!.textContent).toBe(ko['jarvis.ask.error.choose']);
  expect(input().value).toBe('바다는 왜 파랄까?');
  await select('s2');
  expect(input().value).toBe('바다는 왜 파랄까?');
});

it('a dialog opening over the dashboard silently drops a pending typed question', async () => {
  let finish!: (reply: unknown) => void;
  const { calls, store } = await mount({ ai: new Promise(r => { finish = r; }) });
  await select('s2');
  await send('바다는 왜 파랄까?');
  expect(get('.j-waiting')).toBeTruthy();
  // e.g. the host opens the disk cleanup window for a refused delegation
  await act(async () => store.dispatch({ kind: 'shell', shell: { ...store.getState().shell!, dialogOpen: true } }));
  await act(async () => store.dispatch({ kind: 'shell', shell: { ...store.getState().shell!, dialogOpen: false } }));
  await act(async () => finish({ answer: '파란 빛이 산란되기 때문입니다.' }));
  expect(get('[role="alert"]') ?? get('.j-answer')).not.toBeNull();
});

it('a typed draft for a chosen agent disappears with no warning when that agent model changes', async () => {
  const { store, snapshot } = await mount();
  await select('s2');
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input(), 'half-written question');
    input().dispatchEvent(new Event('input', { bubbles: true }));
  });
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: {
    ...snapshot, sessions: snapshot.sessions.map(s => s.id === 's2' ? { ...s, model: 'other' } : s),
  } }));
  await select('s2');
  expect(input().value).toBe('half-written question');
});

it('a general question about another product gets this Mac reading instead of the chosen agent', async () => {
  const { calls } = await mount();
  await select('s2');
  await send('How much disk space does Xcode need?');
  expect(calls('jarvisAsk')).toHaveLength(1);
});
