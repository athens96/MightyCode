// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { Store } from '../store/store';
import type { AppSnapshot, RunSession } from '../store/models';
import { applyHostPush, resetHostCapabilities } from '../slot/host';
import { translator } from '../i18n/locale';
import type { LoopRecord } from '../loops/types';
import { Composer } from './Composer';
import type { ComposerState } from './types';
import * as voice from './VoiceInput';

const session: RunSession = {
  id: 'p', workspaceId: 'w', kind: 'claude', provider: 'codex', model: 'default',
  status: 'idle', title: 'Codex', createdAt: '', logs: [], draft: '최근 대화를 요약해 줘',
  settings: { permissionMode: 'onRequest', effort: 'default', maxTurns: null, maxBudgetUsd: null },
  bot: { handle: '도우미', instructions: 'keep this out of the request' }, resumeId: 'thread',
};
const state = {
  paneId: 'p', kind: 'claude', attachments: [], primary: 'send', primaryEnabled: true,
  pills: { provider: 'codex', model: 'Codex', permission: '승인 요청', contextPercent: null },
  placeholderKey: 'composer.placeholder.idle', queue: { held: [], items: [] },
} as unknown as ComposerState;
const container = document.createElement('div');
let root: ReturnType<typeof createRoot>;
let store: Store;
const testId = (id: string) => container.querySelector<HTMLButtonElement>(`[data-testid="${id}"]`)!;
const editor = () => container.querySelector('textarea')!;
const primary = () => testId('composer-primary');
const toggle = () => testId('composer-computer');
const click = (id: string) => act(() => testId(id).click());
const enter = (init: KeyboardEventInit = {}) => act(() => {
  editor().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, ...init }));
});
const subject = () => container.querySelector<HTMLInputElement | HTMLSelectElement>('[data-testid="computer-subject"]')!;
function type(field: HTMLInputElement | HTMLTextAreaElement, text: string) {
  const set = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')!.set!;
  act(() => { set.call(field, text); field.dispatchEvent(new Event('input', { bubbles: true })); });
}
function snapshot(current = session, remote = false) {
  store.dispatch({ kind: 'snapshot', snapshot: {
    activeWorkspaceId: 'w', activeSessionId: 'p',
    workspaces: [{ id: 'w', name: 'Local', ...(remote ? { ssh: { host: 'elsewhere' } } : {}) }],
    sessions: [current],
  } as AppSnapshot });
}

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  applyHostPush({ kind: 'host', platform: 'macos', surfaces: { terminal: 'native' } });
  document.body.append(container);
  root = createRoot(container);
  store = new Store();
});
afterEach(() => {
  act(() => root.unmount());
  container.remove();
  resetHostCapabilities();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});
async function mount(call = vi.fn().mockResolvedValue({ paneId: 'p' }), current = session) {
  snapshot(current);
  store.dispatch({ kind: 'composer', state });
  const services = { bridge: { call }, store, t: translator([ko]) } as unknown as AppServices;
  await act(async () => root.render(
    createElement(ServicesContext.Provider, { value: services }, createElement(Composer, { session: current })),
  ));
  return call;
}

it('keeps the named chat and sends only the selected room and existing request once', async () => {
  let accept!: (value: unknown) => void;
  const receipt = new Promise<unknown>(resolve => { accept = resolve; });
  const call = await mount(vi.fn().mockReturnValue(receipt));
  expect(toggle().getAttribute('aria-label')).toBe('컴퓨터 사용');
  click('composer-computer');
  click('computer-chat');
  expect(primary().disabled).toBe(true);
  expect(container.textContent).toContain('읽음');
  type(subject() as HTMLInputElement, '업무 공유');
  expect(container.textContent).toContain('이 채팅');
  expect(primary().disabled).toBe(false);
  enter({ metaKey: true });
  enter({ ctrlKey: true });
  enter({ shiftKey: true });
  enter({ isComposing: true });
  expect(call).not.toHaveBeenCalled();
  enter();
  enter();
  expect(editor().value).toBe(session.draft);
  expect(store.getState().pending.p).toBeUndefined();
  expect(call).toHaveBeenCalledExactlyOnceWith('computerUseSend', {
    paneId: 'p', workspaceId: 'w', provider: 'codex', permissionMode: 'onRequest',
    botHandle: '도우미', resumeId: 'thread', text: session.draft, scenario: 'chat', subject: '업무 공유',
  });
  await act(async () => accept({ paneId: 'p' }));
  expect(editor().value).toBe('');
  expect(toggle().getAttribute('aria-pressed')).toBe('false');
});

it('uses the ordinary send route only after a deliberate close, preserving the request', async () => {
  const call = await mount(vi.fn().mockResolvedValue({ state, outcome: 'started', draft: '' }));
  click('composer-computer');
  click('computer-web');
  type(subject() as HTMLInputElement, 'https://127.0.0.1/');
  enter();
  expect(call).not.toHaveBeenCalled();
  type(subject() as HTMLInputElement, 'https://docs.example.com/');
  expect(primary().disabled).toBe(false);
  click('composer-computer');
  expect(editor().value).toBe(session.draft);
  await act(async () => primary().click());
  expect(call).toHaveBeenCalledExactlyOnceWith('send', expect.objectContaining({ text: session.draft }));
});

it('rechecks the live permission and bot metadata even if the outer composer props are memoized', async () => {
  const call = await mount();
  click('composer-computer');
  act(() => snapshot({ ...session, settings: { ...session.settings, permissionMode: 'acceptEdits' } }));
  expect(container.textContent).toContain('승인 요청');
  expect(primary().disabled).toBe(true);
  enter();
  expect(call).not.toHaveBeenCalled();
  act(() => snapshot({ ...session, bot: null, resumeId: undefined }));
  await act(async () => primary().click());
  expect(call).toHaveBeenCalledExactlyOnceWith('computerUseSend', {
    paneId: 'p', workspaceId: 'w', provider: 'codex', permissionMode: 'onRequest',
    text: session.draft, scenario: 'direct',
  });
});

it('retains the draft and app on a refused or mismatched receipt, without sending an ordinary chat', async () => {
  const call = await mount(vi.fn().mockRejectedValueOnce(new Error('거절됨')).mockResolvedValue({ paneId: 'other' }));
  click('composer-computer');
  click('computer-app');
  expect(subject().textContent).toContain('계산기');
  act(() => { subject().value = 'calculator'; subject().dispatchEvent(new Event('change', { bubbles: true })); });
  await act(async () => primary().click());
  expect(container.textContent).toContain('거절됨');
  expect(subject().value).toBe('calculator');
  await act(async () => primary().click());
  expect(editor().value).toBe(session.draft);
  expect(subject().value).toBe('calculator');
  expect(call.mock.calls.some(([name]) => name === 'send')).toBe(false);
});

it('keeps computer work out of queues, worktrees, remote sessions and slash commands', async () => {
  const call = await mount();
  click('composer-computer');
  for (const change of [
    { busy: true, primary: 'worktree', worktree: true }, { checkingRuntime: true },
    { hold: 'Codex' }, { primary: 'queue' }, { attachments: [{ id: 'a', name: 'a', mediaType: 'text/plain', size: 1 }] },
  ] as Partial<ComposerState>[]) {
    act(() => store.dispatch({ kind: 'composer', state: { ...state, ...change } }));
    expect(primary().disabled).toBe(true);
    enter();
  }
  act(() => store.dispatch({ kind: 'composer', state }));
  act(() => snapshot(session, true));
  enter();
  expect(primary().disabled).toBe(true);
  act(() => snapshot());
  type(editor(), '/automate work');
  enter();
  expect(primary().disabled).toBe(true);
  expect(call).not.toHaveBeenCalled();
});

it('keeps a real CLI style row usable on narrow panes and avoids collapsing a draft before measurement', async () => {
  vi.stubGlobal('ResizeObserver', class {
    constructor(readonly resize: (entries: unknown[]) => void) {}
    observe() { this.resize([{ contentRect: { width: 310 } }]); }
    disconnect() {}
  });
  const call = await mount();
  act(() => store.dispatch({ kind: 'composer', state: { ...state, style: { label: 'CLI', hint: '', badge: null, enabled: true } } }));
  expect(container.querySelector('[data-pill="options"]')).not.toBeNull();
  expect(editor().style.height).not.toBe('0px');
  click('composer-computer');
  type(editor(), '계산기를 열어 줘');
  await act(async () => primary().click());
  expect(call).toHaveBeenCalledExactlyOnceWith('computerUseSend', expect.objectContaining({ scenario: 'direct', text: '계산기를 열어 줘' }));
});

it('cannot send a pending hands-free transcription, even if the microphone had started earlier', async () => {
  const listen = vi.spyOn(voice, 'useComposerVoice');
  const call = await mount();
  act(() => store.dispatch({ kind: 'snapshot', snapshot: { ...store.getState().snapshot!, voiceHandsFree: true } }));
  expect(listen.mock.lastCall![0].handsFree).toBe(true);
  click('composer-computer');
  expect(listen.mock.lastCall![0].handsFree).toBe(false);
  act(() => listen.mock.lastCall![0].onAutoSend?.('추가 음성 요청'));
  expect(editor().value).toContain('추가 음성 요청');
  expect(call).not.toHaveBeenCalled();
});

it('blocks sleeping, fallback, guided, delegated and loop runs even after selecting computer use', async () => {
  const call = await mount();
  click('composer-computer');
  for (const change of [
    { bot: { handle: '도우미', asleep: true } }, { bot: { handle: '도우미', fallbackOrigin: { provider: 'claude' } } },
    { parentSessionId: 'parent' }, { ownerSessionId: 'owner' }, { compareMember: { group: 'g', parentId: 'p' } },
    { askTarget: 'target' }, { kind: 'shell' }, { provider: 'gemini' },
  ]) {
    act(() => snapshot({ ...session, ...change }));
    expect(primary().disabled).toBe(true);
    enter();
  }
  act(() => snapshot());
  act(() => store.dispatch({ kind: 'composer', state: { ...state, guided: { waiting: true } } }));
  enter();
  act(() => store.dispatch({ kind: 'composer', state }));
  for (const phase of ['paused', 'running']) {
    act(() => store.dispatch({ kind: 'loops', loops: [{ paneId: 'p', state: phase } as LoopRecord] }));
    expect(primary().disabled).toBe(true);
    enter();
  }
  expect(editor().value).toBe(session.draft);
  expect(call).not.toHaveBeenCalled();
});

it('offers Windows apps in an eligible Claude chat and omits previous targets on a scenario change', async () => {
  applyHostPush({ kind: 'host', platform: 'windows', surfaces: { terminal: 'web' } });
  const call = await mount(vi.fn().mockResolvedValue({ paneId: 'p' }), {
    ...session, provider: 'claude', bot: null, settings: { ...session.settings, permissionMode: 'acceptEdits' },
  });
  act(() => store.dispatch({ kind: 'composer', state: { ...state, pills: { ...state.pills!, provider: 'claude' } } }));
  click('composer-computer');
  click('computer-app');
  expect(subject().textContent).toContain('메모장');
  expect(subject().textContent).not.toContain('미리 알림');
  click('computer-chat');
  type(subject() as HTMLInputElement, '회의');
  click('computer-web');
  expect(subject().value).toBe('');
  type(subject() as HTMLInputElement, 'https://docs.example.com/start');
  await act(async () => primary().click());
  expect(call).toHaveBeenCalledExactlyOnceWith('computerUseSend', expect.objectContaining({
    provider: 'claude', permissionMode: 'acceptEdits', scenario: 'web', subject: 'https://docs.example.com/start',
  }));
});
