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

it('answers on the device even with no panes, no mic, and no account', async () => {
  const { calls, speak } = await mount({ empty: true, muted: true });
  expect(get(talk)).toBeNull();
  expect(target().disabled).toBe(true);
  await click('.j-prompts > .j-small-action');
  expect(get('.j-answer')?.textContent).toContain('쿠팡플레이');
  await send('얼마나 남았어?');
  expect(calls('jarvisNowPlaying')).toHaveLength(2);
  expect(get('.j-dialogue')!.textContent).toContain('4분 남았');
  expect(speak).not.toHaveBeenCalled();
  await click('.j-from button');
  expect(speak).toHaveBeenCalledOnce();
  await key('Escape');
  expect(isReadingAloud()).toBe(false);
  await send('바다는 왜 파랄까?');
  expect(get('[role="alert"]')!.textContent).toBe(ko['jarvis.ask.error.none']);
  expect(calls('jarvisAsk')).toEqual([]);
});

it('takes one question per press, stops after silence, reads the answer once and never starts a task', async () => {
  vi.useFakeTimers();
  const { calls, field, speak, call } = await mount();
  expect(calls('voiceStart')).toEqual([]);
  await click(talk);
  const id = field();
  expect(id).toMatch(/^:field:jarvis-question-/);
  expect(isDictating()).toBe(true);
  await push(id, 'partial', '지금 쿠팡플레이');
  expect(get('.j-mic-partial')!.textContent).toBe('지금 쿠팡플레이');
  await act(async () => vi.advanceTimersByTime(HANDS_FREE_SILENCE_MS - 1));
  expect(calls('voiceStop')).toEqual([]);
  await act(async () => vi.advanceTimersByTime(1));
  expect(calls('voiceStop')).toEqual([{ paneId: id, cancel: false }]);
  expect(speak).not.toHaveBeenCalled();
  await push(id, 'result', '지금 쿠팡플레이에서 나오는 내용은?');
  expect(isDictating()).toBe(false);
  expect(speak).toHaveBeenCalledWith(expect.stringContaining('재생 중'), 'ko-KR', expect.any(Function));
  expect(isReadingAloud()).toBe(true);
  await act(async () => speak.mock.calls[0]![2]());
  await push(id, 'result', '늦은 답변');
  await act(async () => vi.advanceTimersByTime(90_000));
  expect(isReadingAloud()).toBe(false);
  expect(speak).toHaveBeenCalledOnce();
  expect(calls('voiceStart')).toHaveLength(1);
  expect(calls('jarvisNowPlaying')).toHaveLength(1);
  expect(call.mock.calls.some(([m]) => ['send', 'jarvisSend', 'jarvisAsk', 'selectSession', 'updateDraft'].includes(m))).toBe(false);
});

it('keeps the spoken draft for a first provider choice without submitting it or changing a busy pane', async () => {
  const { calls, field, speak, snapshot, store, render, delegate } = await mount();
  await key('M', { code: 'KeyM', metaKey: true, shiftKey: true });
  await click('[data-testid="jarvis-finish-mic"]');
  await push(field(), 'result', '바다는 왜 파랄까?');
  expect(speak).toHaveBeenCalledWith(ko['jarvis.ask.error.choose'], 'ko-KR', expect.any(Function));
  await select('s2');
  expect(calls('jarvisAsk')).toHaveLength(0);
  expect(input().value).toBe('바다는 왜 파랄까?');
  expect(isReadingAloud()).toBe(false);
  await key('Enter', { isComposing: true });
  expect(calls('jarvisAsk')).toHaveLength(0);
  await key('Enter');
  expect(calls('jarvisAsk')).toEqual([expect.objectContaining({
    question: '바다는 왜 파랄까?', target: expect.objectContaining({ paneId: 's2', provider: 'codex' }),
    model: 'test', history: [], language: 'ko',
  })]);
  expect(input().value).toBe('');
  expect(localStorage.getItem(targetPreference)).not.toMatch(/private-resume-id|바다|푸릅니다/);
  expect(store.getState().snapshot).toBe(snapshot);
  expect(snapshot.sessions.find(s => s.id === 's2')?.draft).toBe('keep');
  await act(async () => root.render(null));
  await render();
  expect(target().value).toBe('s2');
  expect(get('.j-answer')!.textContent).toContain('푸릅니다');
  await click('[data-testid="jarvis-delegate"]');
  expect(delegate).toHaveBeenCalledWith('s2');
  expect(calls('jarvisSend')).toHaveLength(0);
});

it('reads the isolated answer to a spoken question without replaying it on a later press', async () => {
  const { calls, field, speak } = await mount();
  await select('s2');
  await click(talk);
  await push(field(), 'result', '자비스, 바다 색은?');
  expect(calls('jarvisAsk')[0]?.question).toBe('바다 색은?');
  expect(speak).toHaveBeenCalledWith('바다는 푸릅니다.', 'ko-KR', expect.any(Function));
  expect(calls('jarvisSend')).toEqual([]);
  await click(talk);
  expect(isReadingAloud()).toBe(false);
  expect(calls('voiceStart')).toHaveLength(1);
  await click(talk);
  expect(calls('voiceStart')).toHaveLength(2);
  await key('Escape');
  expect(isDictating()).toBe(false);
  expect(speak).toHaveBeenCalledOnce();
});

it('never passes device readings, repeats, or another agent’s history to the chosen provider', async () => {
  const { calls } = await mount();
  await select('s2');
  await send('바다 색은?');
  await send('다시 말해줘');
  await send('지금 뭐 듣고 있어?');
  await send('더 짧게 말해줘');
  expect(calls('jarvisAsk')).toHaveLength(2);
  expect(calls('jarvisAsk')[1]?.history).toEqual([{ question: '바다 색은?', answer: '**바다**는 푸릅니다.' }]);
  await select('s1');
  expect(get('.j-dialogue')).toBeNull();
  await send('달은 어떻게 생겼어?');
  expect(calls('jarvisAsk')[2]).toMatchObject({ target: { botHandle: 'Atlas' }, history: [] });
  await select('s2');
  expect(get('.j-dialogue')!.textContent).not.toContain('달은');
  await click('.j-prompts > .j-small-action');
  expect(get('.j-dialogue')).toBeNull();
  await send('기억하고 있어?');
  expect(calls('jarvisAsk').at(-1)?.history).toEqual([]);
  expect(calls('jarvisSend')).toHaveLength(0);
});

it('truncates context at four AI turns and never cuts a UTF-16 pair in half', async () => {
  const { calls } = await mount();
  await select('s2');
  await send('discard');
  await send('x'.repeat(1499) + '🌊more');
  for (const q of ['second', 'third', 'fourth', 'fifth']) await send(q);
  const history = calls('jarvisAsk').at(-1)?.history as { question: string }[];
  expect(history.map(h => h.question)).toEqual(['x'.repeat(1499), 'second', 'third', 'fourth']);
});

it('cancels only its own capture, ignores older results and handles a denied microphone', async () => {
  const { calls, field, speak } = await mount();
  await select('s2');
  await click(talk);
  const first = field();
  await key('Escape');
  expect(calls('voiceStop')).toContainEqual({ paneId: first, cancel: true });
  await click(talk);
  expect(first).not.toEqual(field());
  await push(first, 'result', '바다 색은?');
  expect(isDictating()).toBe(true);
  await push(field(), 'permissionDenied');
  expect(get('[role="alert"]')!.textContent).toBe(ko['composer.voice.permissionGuidance']);
  expect(isDictating()).toBe(false);
  expect(calls('jarvisAsk')).toHaveLength(0);
  expect(calls('voiceOpenSettings')).toHaveLength(0);
  expect(speak).not.toHaveBeenCalled();
});

it('drops late permission responses on close and waits for a fresh press', async () => {
  let ready!: () => void;
  const { calls, render } = await mount({ hints: new Promise<void>(r => { ready = r; }) });
  await click(talk);
  expect(isDictating()).toBe(true);
  await act(async () => root.render(null));
  await act(async () => ready());
  await render();
  expect(calls('voiceStart')).toHaveLength(0);
  expect(isDictating()).toBe(false);
});

it('cancels on hide, including while waiting for an answer, and rejects late success', async () => {
  let finish!: (reply: unknown) => void;
  const { calls, field, speak } = await mount({ ai: new Promise(r => { finish = r; }) });
  await select('s2');
  await click(talk);
  await push(field(), 'result', '왜 바다는 파란색이야?');
  expect(get('.j-waiting')).toBeTruthy();
  vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  await act(async () => { document.dispatchEvent(new Event('visibilitychange')); });
  expect(calls('jarvisCancel')).toEqual([{ requestId: calls('jarvisAsk')[0]?.requestId }]);
  await act(async () => finish({ answer: 'late' }));
  expect(get('.j-dialogue')).toBeNull();
  expect(speak).not.toHaveBeenCalled();
});

it('withdraws stale targets, including a workspace that enables sandboxing', async () => {
  const { calls, store, snapshot } = await mount({ ai: new Promise(() => {}) });
  await select('s2');
  await send('바다 색은?');
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: {
    ...snapshot, sessions: snapshot.sessions.map(s => ({ ...s, model: 'changed' })),
  } }));
  expect(calls('jarvisCancel')).toHaveLength(1);
  expect(target().value).toBe('');
  expect(get('.j-dialogue')).toBeNull();
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: {
    ...snapshot, workspaces: snapshot.workspaces.map(w => ({ ...w, sandbox: { enabled: true } })),
  } }));
  expect(target().disabled).toBe(true);
  expect(calls('jarvisAsk')).toHaveLength(1);
});

it('times out an unresponsive bridge and leaves a typed question available to retry', async () => {
  vi.useFakeTimers();
  const { calls } = await mount({ ai: new Promise(() => {}) });
  await select('s2');
  await send('바다는 왜 파랄까?');
  expect(target().disabled).toBe(true);
  await act(async () => vi.advanceTimersByTime(75_000));
  expect(get('[role="alert"]')!.textContent).toBe(ko['jarvis.ask.error.timeout']);
  expect(calls('jarvisCancel')).toHaveLength(1);
  expect(target().disabled).toBe(false);
  expect(input().value).toBe('바다는 왜 파랄까?');
});

it('respects the explicit local Whisper setting even if a browser recognizer exists', async () => {
  const start = vi.fn();
  vi.stubGlobal('SpeechRecognition', class { start = start; });
  const { calls } = await mount({ engine: 'whisper', noNative: true });
  await click(talk);
  expect(start).not.toHaveBeenCalled();
  expect(calls('voiceStart')).toHaveLength(0);
  expect(isDictating()).toBe(false);
  expect(get('[role="alert"]')!.textContent).toBe(ko['settings.voice.activeWhisperMissing']);
});

it('lets the user mute automatic replies while retaining manual replay after reopening', async () => {
  const { field, speak, render } = await mount();
  await click('[data-testid="jarvis-mute"]');
  await act(async () => root.render(null));
  await render();
  expect(get('[data-testid="jarvis-mute"]')!.getAttribute('aria-pressed')).toBe('false');
  await click(talk);
  await push(field(), 'result', '지금 몇 시야?');
  expect(get('.j-answer')).toBeTruthy();
  expect(speak).not.toHaveBeenCalled();
  await click('.j-from button');
  expect(speak).toHaveBeenCalledOnce();
});

it('picks the requested voice language for AI, retaining the interface language for local readings', async () => {
  const { calls, field, speak } = await mount({ voiceLanguage: 'en-US', ai: Promise.resolve({ answer: 'Blue.' }) });
  await select('s2');
  await click(talk);
  await push(field(), 'result', 'What color is the ocean?');
  expect(calls('jarvisAsk')[0]?.language).toBe('en');
  expect(speak).toHaveBeenCalledWith('Blue.', 'en-US', expect.any(Function));
  await key('Escape');
  await click(talk);
  await push(field(), 'result', 'What time is it?');
  expect(speak).toHaveBeenLastCalledWith(expect.any(String), 'ko-KR', expect.any(Function));
  await key('Escape');
  await click('.j-from button');
  expect(speak).toHaveBeenLastCalledWith('Blue.', 'en-US', expect.any(Function));
});

it('cancels capture when a modal covers the dashboard and ignores shortcuts behind it', async () => {
  const { calls, field, render } = await mount();
  await select('s2');
  await click(talk);
  await render(true);
  expect(isDictating()).toBe(false);
  expect(calls('voiceStop')).toContainEqual({ paneId: field(), cancel: true });
  await key('M', { code: 'KeyM', metaKey: true, shiftKey: true });
  await push(field(), 'result', 'What color is the ocean?');
  expect(calls('voiceStart')).toHaveLength(1);
  expect(calls('jarvisAsk')).toHaveLength(0);
});

it('surfaces real speech-engine errors without restoring a cancelled utterance', async () => {
  await mount();
  setTestSpeechSynthesisDriver(undefined);
  const utterances: {onerror?: () => void}[] = [];
  vi.stubGlobal('SpeechSynthesisUtterance', class {});
  vi.stubGlobal('speechSynthesis', { cancel: vi.fn(), speak: (u: object) => utterances.push(u) });
  await send('지금 몇 시야?');
  await click('.j-from button');
  await key('Escape');
  await click('.j-from button');
  await act(async () => utterances[0]!.onerror!());
  expect(isReadingAloud()).toBe(true);
  expect(get('[role="alert"]')).toBeNull();
  await act(async () => utterances[1]!.onerror!());
  expect(isReadingAloud()).toBe(false);
  expect(get('[role="alert"]')!.textContent).toBe(ko['jarvis.briefing.error']);
});

it('uses the microphone meter for the orb and cancels the hard timeout without sending audio', async () => {
  vi.useFakeTimers();
  const { calls, field } = await mount();
  await click(talk);
  await act(async () => { dispatchPanePush({ kind: 'voice', state: 'level', paneId: field(), level: 0.18 }); });
  expect(get('.j-stage')!.style.getPropertyValue('--j-level')).toBe('0.18');
  await act(async () => vi.advanceTimersByTime(45_000));
  expect(calls('voiceStop')).toEqual([{ paneId: field(), cancel: true }]);
  expect(isDictating()).toBe(false);
  expect(get('.j-stage')!.style.getPropertyValue('--j-level')).toBe('');
  expect(get('[role="alert"]')!.textContent).toBe(ko['jarvis.ask.error.timeout']);
  expect(calls('jarvisAsk')).toEqual([]);
});
