// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import type { AppSnapshot, RunSession } from '../store/models';
import type { ComposerState } from '../composer/types';
import { setTestSpeechSynthesisDriver } from '../composer/readAloud';
import { dispatchPanePush } from '../panes/channel';
import { JarvisAssistant } from './Assistant';
import { blockReason, destinations, draftsFor, lastAnswer } from './assistantModel';
import { applications, canUseComputer, computerRequest } from './computerTask';

const pane = (id: string, extra: Partial<RunSession> = {}): RunSession => ({
  id, workspaceId: 'w', kind: 'claude', provider: 'codex', title: 'Desk', model: 'default',
  settings: { permissionMode: 'manual', effort: 'default', maxBudgetUsd: null, maxTurns: null },
  status: 'idle', createdAt: '2026-01-01T00:00:00Z', draft: '', logs: [], ...extra,
});
function snapshot(...sessions: RunSession[]): AppSnapshot {
  return { sessions, activeSessionId: 'one', voiceHandsFree: true, workspaces: [
    { id: 'w', name: 'Office' }, { id: 'remote', name: 'Server', remote: {} }, { id: 'ssh', name: 'SSH', ssh: {} },
  ] } as AppSnapshot;
}
function composer(paneId: string, more: Partial<ComposerState> = {}) {
  return { paneId, pills: { permission: 'Read only' }, queue: { items: [], held: [] }, attachments: [], ...more } as ComposerState;
}

it('offers local agent conversations with distinct labels and respects the bots setting', () => {
  const store = new Store();
  const data = snapshot(pane('one'), pane('two'), pane('bot', { bot: { handle: 'Ada' } }),
    pane('sh', { kind: 'shell' }), pane('child', { parentSessionId: 'one' }),
    pane('remote', { workspaceId: 'remote' }), pane('ssh', { workspaceId: 'ssh' }));
  store.dispatch({ kind: 'snapshot', snapshot: data });
  const choices = destinations(store.getState());
  expect(choices.map((c) => c.target.paneId)).toEqual(['one', 'two', 'bot']);
  expect(new Set(choices.map((c) => c.label)).size).toBe(3);
  expect(choices[2]?.label).toContain('@Ada');
  store.dispatch({ kind: 'snapshot', snapshot: { ...data, botsEnabled: false } });
  expect(destinations(store.getState()).map((c) => c.target.paneId)).toEqual(['one', 'two']);
});

it('blocks stale, busy, unready, approval, and occupied editors', () => {
  const store = new Store();
  const session = pane('one');
  const blocked = (change: Partial<ComposerState>) => blockReason({ ...store.getState(), composers: { one: composer('one', change) } }, session);
  expect(blocked({})).toBeNull();
  const elevated = pane('one');
  elevated.settings.permissionMode = 'fullAccess';
  expect(blockReason({ ...store.getState(), composers: { one: composer('one') } }, elevated)).toBe('preparing');
  expect(blocked({ busy: true })).toBe('blocked');
  expect(blocked({ attachmentsLoading: true })).toBe('draft');
  expect(blocked({ checkingRuntime: true })).toBe('preparing');
  expect(blocked({ hold: 'Codex' })).toBe('preparing');
  expect(blocked({ checkingModels: true })).toBe('preparing');
  expect(blocked({ guided: { waiting: true } })).toBe('blocked');
  expect(blocked({ blocked: 'install' })).toBe('blocked');
  expect(blockReason({ ...store.getState(), cards: { one: [{ kind: 'questionnaire', requestId: 'q', count: 1, questions: [] }] } }, session)).toBe('waiting');
  expect(blockReason(store.getState(), pane('one', { draft: 'my code' }))).toBe('draft');
  expect(blockReason(store.getState(), pane('one', { status: 'running' }))).toBe('working');
});

it('never presents commentary or partial output as the final answer', () => {
  const entry = { kind: 'assistant', id: 'a', timestamp: '', text: 'Progress' } as const;
  const current = pane('one', { status: 'completed', logs: [{ ...entry, phase: 'commentary' }] });
  expect(lastAnswer(current)).toBe('');
  current.logs.push({ ...entry, phase: 'partialAnswer' });
  expect(lastAnswer(current)).toBe('');
  current.logs.push({ ...entry, phase: 'finalAnswer', text: '**Ready**' });
  expect(lastAnswer(current)).toBe('Ready');
  expect(lastAnswer({ ...current, status: 'running' })).toBe('');
});

it('keeps unsent text per destination, declines duplicate submissions and restores failed text across remounts', async () => {
  const store = new Store();
  const drafts = draftsFor(store);
  drafts.edit('one', 'hello');
  const send = vi.fn(async () => { throw new Error('no response'); });
  const first = drafts.send('one', send);
  await draftsFor(store).send('one', send);
  expect(send).toHaveBeenCalledTimes(1);
  expect(drafts.read('two').text).toBe('');
  await first;
  expect(draftsFor(store).read('one')).toEqual({ text: 'hello', failed: true, sending: false });
  await drafts.send('one', async () => true);
  expect(drafts.read('one').text).toBe('');
});

let root: ReturnType<typeof createRoot>;
let container: HTMLElement;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  container = document.body.appendChild(document.createElement('div'));
  root = createRoot(container);
});
afterEach(async () => {
  await act(async () => root.unmount());
  document.body.replaceChildren();
  setTestSpeechSynthesisDriver(undefined);
  vi.unstubAllGlobals();
});

async function mount(...sessions: RunSession[]) {
  const store = new Store();
  store.dispatch({ kind: 'snapshot', snapshot: snapshot(...sessions) });
  const call = vi.fn(async (method: string, args: { paneId: string }) => {
    if (method === 'composerState') return composer(args.paneId);
    if (method === 'voiceStatus') return { nativeAvailable: true };
    if (method === 'voiceStart') return { started: true };
    return true;
  });
  const services = { store, bridge: { call }, t: translator([en]) } as unknown as AppServices;
  const props = { onOpenPane: vi.fn(), onOpenCode: vi.fn(), onActivity: vi.fn() };
  const render = () => act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(JarvisAssistant, props))));
  await render();
  const input = () => container.querySelector('textarea')!;
  const type = (text: string) => act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input(), text);
    input().dispatchEvent(new Event('input', { bubbles: true }));
  });
  const enter = (extra?: KeyboardEventInit) => act(async () => {
    input().dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true, ...extra }));
  });
  return { store, call, props, render, type, input, enter };
}

function localPane(id: string) {
  const session = pane(id);
  session.settings.permissionMode = 'onRequest';
  return session;
}

const pickComputer = (name: string) => act(async () => {
  container.querySelector<HTMLButtonElement>('[data-testid="jarvis-task-' + name + '"]')!.click();
});
const setSubject = (value: string) => act(async () => {
  const input = container.querySelector<HTMLInputElement>('input.j-computer-subject')!;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value);
  input.dispatchEvent(new Event('input', { bubbles: true }));
});

it('requires an explicit task, valid public address and send before delegating research', async () => {
  const { type, enter, input, call } = await mount(localPane('one'));
  await type('Find the date');
  await pickComputer('web');
  expect(input().value).toBe('Find the date');
  for (const url of ['http://example.org', 'https://127.0.0.1', 'https://me:x@example.org', 'https://example.org/?token=x']) {
    await setSubject(url);
    await enter();
  }
  await setSubject('https://example.org/news');
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
  await enter();
  expect(call).toHaveBeenCalledWith('jarvisSend', expect.objectContaining({
    text: expect.stringMatching(/mighty_browser_research.*example.org\/news.*\nFind the date$/),
  }));
  expect(input().value).toBe('');
  expect(container.querySelector('.j-computer-subject')).toBeNull();
});

it('keeps the exact room bound to the original conversation and does not grant approval', async () => {
  const { type, enter, render, call } = await mount(localPane('one'), localPane('two'));
  await pickComputer('chat');
  await setSubject('Design "review"');
  await type('Draft only');
  await act(async () => root.render(null));
  await render();
  const switchPane = (id: string) => act(async () => {
    const select = container.querySelector<HTMLSelectElement>('.jarvis-assistant-target select')!;
    select.value = id;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await switchPane('two');
  expect(container.querySelector('.j-computer-subject')).toBeNull();
  await switchPane('one');
  expect(container.querySelector<HTMLInputElement>('.j-computer-subject')!.value).toBe('Design "review"');
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
  await enter();
  expect(call).toHaveBeenCalledWith('jarvisSend', expect.objectContaining({
    target: expect.objectContaining({ paneId: 'one' }),
    text: expect.stringContaining(JSON.stringify('Design "review"')),
  }));
  expect(call.mock.calls.filter(([m]) => m === 'jarvisSend')).toHaveLength(1);
});

it('rejects unavailable apps and disables desktop shortcuts for bots and read-only targets', async () => {
  const { type, input } = await mount(pane('one'));
  await type('Keep this');
  await pickComputer('app');
  expect(input().value).toBe('Keep this');
  expect(container.querySelector('.j-computer-subject')).toBeNull();
  const target = { paneId: 'one', workspaceId: 'w', provider: 'claude', permissionMode: 'acceptEdits' };
  expect(canUseComputer(target)).toBe(true);
  expect(canUseComputer({ ...target, provider: 'codex' })).toBe(false);
  expect(canUseComputer({ ...target, botHandle: 'worker' })).toBe(false);
  expect(canUseComputer({ ...target, provider: 'other' })).toBe(false);
  expect(canUseComputer({ ...target, permissionMode: 'plan' })).toBe(false);
  expect(applications(true)).toContain('textedit');
  expect(applications(false)).toContain('notepad');
  for (const subject of ['notepad', 'kakaotalk', 'terminal']) {
    expect(computerRequest(translator([en]), target, { scenario: 'app', subject }, 'open', true)).toBe('');
  }
});

it('uses the chosen app id, preserves the request and waits for send', async () => {
  const { type, enter, call } = await mount(localPane('one'));
  await pickComputer('app');
  await type('Open it');
  await enter();
  await act(async () => {
    const select = container.querySelector<HTMLSelectElement>('select.j-computer-subject')!;
    select.value = 'calculator';
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
  await enter();
  expect(call).toHaveBeenCalledWith('jarvisSend', expect.objectContaining({
    text: expect.stringMatching(/mighty_computer.*"calculator".*\nOpen it$/),
  }));
});

it('sends once to the visible target, preserves others’ drafts, and never submits an IME confirmation', async () => {
  const { type, enter, input, call, props } = await mount(pane('one'));
  await type('안녕하세요');
  await enter({ isComposing: true });
  await enter({ repeat: true });
  const hidden = document.body.appendChild(document.createElement('div'));
  hidden.dataset.sessionId = 'one';
  const code = hidden.appendChild(document.createElement('textarea'));
  code.dataset.testid = 'composer-input';
  code.value = 'not yet mirrored';
  await enter();
  expect(code.value).toBe('not yet mirrored');
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
  hidden.remove();
  await enter();
  expect(call).toHaveBeenCalledWith('jarvisSend', {
    target: { workspaceId: 'w', paneId: 'one', provider: 'codex', permissionMode: 'manual' }, text: '안녕하세요',
  });
  expect(input().value).toBe('');
  await act(async () => container.querySelector<HTMLButtonElement>('[aria-label="Open conversation"]')!.click());
  expect(props.onOpenPane).toHaveBeenCalledWith('one');
});

it('keeps an unsent draft bound to its destination through mode switches and permission changes', async () => {
  const { store, render, type, input, call, enter } = await mount(pane('one'), pane('two'));
  await type('review it');
  await act(async () => root.render(null));
  await render();
  expect(input().value).toBe('review it');
  const promoted = pane('one');
  promoted.settings.permissionMode = 'fullAccess';
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: snapshot(promoted, pane('two')) }));
  expect(input().readOnly).toBe(true);
  expect(input().value).toBe('review it');
  await enter();
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
});

it.each([undefined, 'second'])('keeps the old draft protected after a conversation changes to %s', async (resumeId) => {
  const { store, call, type, input, enter } = await mount(pane('one', { resumeId: 'first' }));
  await type('old conversation only');
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: snapshot(pane('one', { resumeId })) }));
  expect(input().readOnly).toBe(true);
  expect(input().value).toBe('old conversation only');
  await enter();
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
  const selector = container.querySelector('select')!;
  await act(async () => {
    selector.value = 'one';
    selector.dispatchEvent(new Event('change', { bubbles: true }));
  });
  expect(input().value).toBe('');
});

it('keeps progress and the final answer when the first request receives its conversation id before acknowledgement', async () => {
  const { store, call, props, type, input, enter } = await mount(pane('one'));
  let accept!: (result: true) => void;
  call.mockImplementationOnce(() => new Promise<true>((resolve) => { accept = resolve; }));
  await type('first');
  await enter();
  const running = pane('one', { resumeId: 'current', status: 'running' });
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: snapshot(running) }));
  expect(container.textContent).not.toContain(en['jarvis.assistant.lost']);
  expect(input().readOnly).toBe(true);
  await act(async () => accept(true));
  expect(input().value).toBe('');
  expect(props.onActivity).toHaveBeenLastCalledWith('thinking');
  const done = pane('one', {
    resumeId: 'current', status: 'completed',
    logs: [{ id: 'a', kind: 'assistant', phase: 'finalAnswer', timestamp: '', text: 'First answer' }],
  });
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: snapshot(done) }));
  expect(container.textContent).toContain('First answer');
  await type('follow up');
  await enter();
  expect(call).toHaveBeenCalledWith('jarvisSend', {
    target: expect.objectContaining({ paneId: 'one', resumeId: 'current' }), text: 'follow up',
  });
});

it('does not carry an unsubmitted draft into a newly assigned conversation', async () => {
  const { store, call, type, input, enter } = await mount(pane('one'));
  await type('do not move');
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: snapshot(pane('one', { resumeId: 'other' })) }));
  expect(input().readOnly).toBe(true);
  expect(input().value).toBe('do not move');
  await enter();
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
});

it('leaves an old draft behind if network access changes within the same permission mode', async () => {
  const agent = pane('one');
  agent.settings.permissionMode = 'onRequest';
  const { store, call, type, input, enter } = await mount(agent);
  await type('stay offline');
  const online = { ...agent, settings: { ...agent.settings, networkAccess: true, webSearch: 'live' } };
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: snapshot(online) }));
  expect(input().readOnly).toBe(true);
  expect(input().value).toBe('stay offline');
  await enter();
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
  expect(destinations(store.getState())[0]!.target).toMatchObject({ networkAccess: true, webSearch: 'live' });
});

it('consumes Escape to cancel the microphone before leaving Jarvis', async () => {
  const { call } = await mount(pane('one'));
  await act(async () => {
    container.querySelector('[data-testid="jarvis-mic"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
  });
  const escape = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
  await act(async () => { document.dispatchEvent(escape); });
  expect(escape.defaultPrevented).toBe(true);
  expect(call).toHaveBeenCalledWith('voiceStop', { paneId: expect.stringMatching(/^one:field:jarvis-/), cancel: true });
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
});

it('uses an isolated microphone, never auto-sends and cancels when leaving the dashboard', async () => {
  const { input, call, props } = await mount(pane('one'));
  const start = () => act(async () => {
    container.querySelector('[data-testid="jarvis-mic"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
  });
  expect(call).not.toHaveBeenCalledWith('voiceStart', expect.anything());
  await start();
  const field = call.mock.calls.find(([method]) => method === 'voiceStart')![1].paneId;
  expect(field).toMatch(/^one:field:jarvis-/);
  expect(props.onActivity).toHaveBeenCalledWith('listening');
  await act(async () => dispatchPanePush({ kind: 'voice', state: 'result', paneId: field, text: 'hello' }));
  expect(input().value).toBe('hello');
  expect(call).not.toHaveBeenCalledWith('jarvisSend', expect.anything());
  await start();
  await act(async () => root.render(null));
  expect(call).toHaveBeenCalledWith('voiceStop', { paneId: field, cancel: true });
});

it('does not redirect a lost pane’s draft or update the original conversation when changing destinations', async () => {
  const { store, call, type, input, enter } = await mount(pane('one'), pane('two'));
  await type('for the first');
  await act(async () => store.dispatch({ kind: 'snapshot', snapshot: snapshot(pane('two')) }));
  await enter();
  expect(input().readOnly).toBe(true);
  expect(input().value).toBe('for the first');
  const select = container.querySelector('select')!;
  await act(async () => {
    select.selectedIndex = 1;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  expect(input().value).toBe('');
  await type('for the second');
  await enter();
  expect(call).toHaveBeenCalledWith('jarvisSend', {
    target: { workspaceId: 'w', paneId: 'two', provider: 'codex', permissionMode: 'manual' }, text: 'for the second',
  });
  expect(call.mock.calls.map(([method]) => method)).not.toContain('updateDraft');
});

it('links to code mode when this machine has no eligible agent', async () => {
  const { props, call } = await mount(pane('one', { kind: 'shell' }));
  expect(container.textContent).toContain(en['jarvis.assistant.empty']);
  await act(async () => container.querySelector('button')!.click());
  expect(props.onOpenCode).toHaveBeenCalledOnce();
  expect(call).not.toHaveBeenCalled();
});

it('only reads the answer on request and stops its playback when the panel closes', async () => {
  vi.stubGlobal('speechSynthesis', {});
  const speaker = { speak: vi.fn(() => true), cancel: vi.fn() };
  setTestSpeechSynthesisDriver(speaker);
  const { props } = await mount(pane('one', {
    status: 'completed',
    logs: [{ id: 'a', kind: 'assistant', phase: 'finalAnswer', timestamp: '', text: 'Mission **complete**' }],
  }));
  expect(speaker.speak).not.toHaveBeenCalled();
  await act(async () => container.querySelector<HTMLButtonElement>('[aria-label="Listen to answer"]')!.click());
  expect(speaker.speak).toHaveBeenCalledWith('Mission complete', expect.any(String), expect.any(Function));
  expect(props.onActivity).toHaveBeenCalledWith('speaking');
  speaker.cancel.mockClear();
  await act(async () => root.render(null));
  expect(speaker.cancel).toHaveBeenCalledOnce();
});
