// @vitest-environment jsdom
// What each answer on the cards over the composer sends to the host: a permission, a plan, a question, an Antigravity tool and a
// command waiting in the terminal. A wrong word here allows what the person refused.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { Cards } from './Cards';
import type { AntigravityCard, Card, PermissionCard, PlanCard, QuestionnaireCard, TerminalPromptCard } from './types';

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
const t = translator([ko]);
let store: Store;
let root: ReturnType<typeof createRoot>;

const permission: PermissionCard = {
  kind: 'permission', requestId: 'r1', title: '권한', tool: 'Bash', fields: [], canAllow: true, inputJson: '{}', rawJson: 'JSON',
  onceOnly: '', deny: '거부', allowOnce: '한 번 허용', allowAlways: '항상',
};
const plan: PlanCard = { kind: 'plan', requestId: 'plan-1', count: 1, received: '', plan: '# 계획', actionsOnly: true, sending: false };
const antigravity: AntigravityCard = { kind: 'antigravity', cardId: 'c1', runId: 'run', actions: [], busy: false, canAllow: true, canAllowAlways: true };
const terminal: TerminalPromptCard = { kind: 'terminalPrompt', promptId: 't1', text: 'Password:', options: [], input: 'secret' };
const questions: QuestionnaireCard = {
  kind: 'questionnaire', requestId: 'q1', count: 1, allowPartial: true,
  questions: ['색', '크기'].map((question) => ({
    header: question, question, multiSelect: false, options: [{ label: question + ' 1', description: '' }, { label: question + ' 2', description: '' }],
  })),
};

/** Every call but the first read of the cards. */
const sent = () => call.mock.calls.filter(([method]) => method !== 'cards');
const button = (answer: string) => host.querySelector<HTMLButtonElement>(`[data-answer="${answer}"]`)!;
const press = (answer: string) => act(async () => button(answer).click());
const type = (value: string) => act(async () => {
  const field = host.querySelector<HTMLInputElement | HTMLTextAreaElement>('input, textarea')!;
  Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')!.set!.call(field, value);
  field.dispatchEvent(new Event('input', { bubbles: true }));
});
const push = (...cards: Card[]) => act(async () => store.dispatch({ kind: 'cards', paneId: 'p', cards }));
const draw = () => act(async () => root.render(createElement(ServicesContext.Provider,
  { value: { bridge: { call }, store, t } as unknown as AppServices }, createElement(Cards, { paneId: 'p' }))));

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  call.mockReset().mockResolvedValue(null);
  sessionStorage.clear();
  store = new Store();
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  vi.unstubAllGlobals();
});

it.each([
  ['deny', { allow: false }],
  ['allow', { allow: true }],
  ['always', { allow: true, always: true }],
])('sends the permission answer %s exactly as pressed', async (answer, says) => {
  await draw();
  await push(permission);
  await press(answer);
  expect(sent()).toEqual([['permissionAnswer', { paneId: 'p', requestId: 'r1', ...says }]]);
});

it('offers only the refusal of a request that cannot be allowed', async () => {
  await draw();
  await push({ ...permission, canAllow: false, cannotAllow: '허용할 수 없음' });
  expect(['deny', 'always', 'allow'].map((answer) => button(answer).disabled)).toEqual([false, true, true]);
});

it.each(['cancel', 'approveConfirm', 'approveAuto'])('sends the plan decision %s exactly as pressed', async (decision) => {
  await draw();
  await push(plan);
  await press('plan-' + decision);
  expect(sent()).toEqual([['planAnswer', { paneId: 'p', requestId: 'plan-1', decision, feedback: undefined }]]);
});

it('sends a plan back with the words typed, and not without any', async () => {
  await draw();
  await push(plan);
  await press('plan-revise-open');
  expect(button('plan-revise-send').disabled).toBe(true);
  await type('테스트부터');
  await press('plan-revise-send');
  expect(sent()).toEqual([['planAnswer', { paneId: 'p', requestId: 'plan-1', decision: 'revise', feedback: '테스트부터' }]]);
});

it.each([['deny', 'Deny'], ['always', 'Always'], ['once', 'Once']])('sends the Antigravity answer %s as %s', async (answer, decision) => {
  await draw();
  await push(antigravity);
  await press(answer);
  expect(sent()).toEqual([['antigravityAnswer', { paneId: 'p', cardId: 'c1', decision }]]);
});

it('says why the host refused an Antigravity answer', async () => {
  await draw();
  await push(antigravity);
  call.mockResolvedValue('이미 끝난 요청입니다');
  await press('once');
  expect(host.querySelector('[role="alert"]')!.textContent).toBe('이미 끝난 요청입니다');
});

it('refuses a question on cancel, and marks an answer to some of the questions as partial', async () => {
  await draw();
  await push(questions);
  await press('cancel');
  expect(sent()).toEqual([['permissionAnswer', { paneId: 'p', requestId: 'q1', allow: false }]]);
  call.mockClear();
  await push({ ...questions, requestId: 'q2' });
  await press('option-0-1');
  await act(async () => [...host.querySelectorAll('button')].find((item) => item.textContent === t('phone.questionnaire.partial', { count: 1, total: 2 }))!.click());
  expect(sent()).toEqual([['questionnaireAnswer', {
    paneId: 'p', requestId: 'q2', partial: true, answers: [{ picks: ['색 2'], custom: null }, { picks: [], custom: null }],
  }]]);
});

it('types a secret into the terminal once, and keeps it out of the field from then on', async () => {
  await draw();
  await push(terminal);
  call.mockImplementation(() => new Promise(() => {}));
  await type('hunter2');
  const field = host.querySelector('input')!;
  const enter = () => field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
  // Two presses before the page draws again.
  await act(async () => { enter(); enter(); });
  expect(sent()).toEqual([['terminalPromptAnswer', { paneId: 'p', promptId: 't1', answer: 'text', text: 'hunter2' }]]);
  expect(field.value).toBe('');
});

it.each([{ isComposing: true }, { keyCode: 229 }])('leaves an Enter of the input method (%o) to the word being composed', async (extra) => {
  await draw();
  await push({ ...terminal, input: 'text' });
  await type('한');
  const enter = (init: object) => act(async () => { host.querySelector('input')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true, ...init })); });
  await enter(extra);
  expect(sent()).toEqual([]);
  await enter({});
  expect(sent()).toEqual([['terminalPromptAnswer', { paneId: 'p', promptId: 't1', answer: 'text', text: '한' }]]);
});

it('answers yes or no in the terminal once for two quick presses', async () => {
  await draw();
  await push({ ...terminal, input: 'yesNo' });
  call.mockImplementation(() => new Promise(() => {}));
  await act(async () => { button('no').click(); button('yes').click(); });
  expect(sent()).toEqual([['terminalPromptAnswer', { paneId: 'p', promptId: 't1', answer: 'no', text: undefined }]]);
});

it('keeps a card pushed while the first read was on its way', async () => {
  let read = (_: unknown) => {};
  call.mockImplementation(() => new Promise((resolve) => { read = resolve; }));
  await draw();
  await push(permission);
  await act(async () => read([]));
  expect(host.querySelector('[data-card="permission"]')).not.toBeNull();
});

it('takes the error of a failed answer away with the last card', async () => {
  await draw();
  await push(permission);
  call.mockRejectedValue(new Error('연결이 끊겼습니다'));
  await press('allow');
  expect(host.querySelector('.card-error')!.textContent).toBe('연결이 끊겼습니다');
  expect(button('allow').disabled).toBe(false);
  await push();
  expect(host.querySelector('.card-error')).toBeNull();
});
