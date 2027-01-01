// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices, useStoreSelector } from '../app/context';
import { Cards } from '../cards/Cards';
import type { Card, PermissionCard } from '../cards/types';
import { translator } from '../i18n/locale';
import type { PaneInfo, ShellModel } from '../shell/types';
import { Store } from '../store/store';
import { WaitingRows } from './WaitingRows';
import { desktopWork } from './waiting';

const pane = (id: string) => ({ id, title: '창 ' + id, agentLabel: 'Codex', workspaceId: 'ws', waiting: 1, pendingRequestId: id });
const permission = (requestId: string): PermissionCard => ({
  kind: 'permission', requestId, title: '파일 편집', tool: 'Edit', path: requestId + '.md', reason: '오타 수정',
  fields: [], canAllow: true, inputJson: '{}', rawJson: 'JSON', onceOnly: '한 번만 적용', deny: '거절', allowOnce: '허용',
});
const call = vi.fn<(method: string, args: { paneId: string }) => Promise<unknown>>();
const host = document.createElement('div');
let root: ReturnType<typeof createRoot>;
let store: Store;
function Inbox() {
  const panes = useStoreSelector((state) => desktopWork(state.shell).waiting);
  return createElement(WaitingRows, { panes });
}
const shell = (...panes: Partial<PaneInfo>[]) => store.dispatch({ kind: 'shell', shell: { panes, workspaces: [] } as unknown as ShellModel });
const push = (...cards: Card[]) => store.dispatch({ kind: 'cards', paneId: 'a', cards });
const find = (selector: string) => host.querySelector<HTMLButtonElement>(selector)!;
const click = (selector: string) => act(async () => find(selector).click());
const row = '[data-pane-id="a"] .review-decision';

// jsdom does not perform the native button click on keydown.
const enter = (repeat: boolean) => {
  const event = new KeyboardEvent('keydown', { key: 'Enter', repeat, bubbles: true, cancelable: true });
  document.activeElement!.dispatchEvent(event);
  if (!event.defaultPrevented) (document.activeElement as HTMLButtonElement).click();
};

beforeEach(async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  document.body.appendChild(host);
  root = createRoot(host);
  store = new Store();
  shell(pane('a'), pane('b'));
  call.mockReset().mockImplementation(async (method, args) => method === 'cards' ?
    [permission(args.paneId), { kind: 'nextActions', actions: ['unrelated'] }] : null);
  const services = { store, bridge: { call }, t: translator([ko]) } as unknown as AppServices;
  await act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, createElement(Inbox))));
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

it('loads one decision, defers without sending and removes the marker on replacement', async () => {
  expect(call).not.toHaveBeenCalled();
  expect(find(row).textContent).toContain('처음 확인');
  await click(row);
  expect(document.activeElement).toBe(find('.decision-detail'));
  expect(find('.decision-detail').textContent).toContain('창 a · Codex');
  expect(find('.decision-detail').textContent).toContain('오타 수정');
  expect(find('.decision-facts').textContent).toBe('대상a.md영향한 번만 적용');
  expect(host.textContent).not.toContain('unrelated');
  await click('.decision-hold');
  expect(document.activeElement).toBe(find(row));
  expect(find('.decision-detail')).toBeNull();
  expect(find(row).textContent).toContain(ko['review.held']);
  expect(find(row).textContent).toContain('a.md');
  expect(call.mock.calls).toEqual([['cards', { paneId: 'a' }]]);
  await act(async () => shell({ ...pane('a'), pendingRequestId: 'new' }));
  expect(find('.decision-held')).toBeNull();
  expect(host.textContent).not.toContain('a.md');
});

it('routes folder settings to the pane and never fetches its cards', async () => {
  await act(async () => shell({ ...pane('a'), pendingRepoConfig: true }));
  await click(row);
  expect(call.mock.calls).toEqual([['hideDashboard', undefined], ['selectSession', { id: 'a' }]]);
});

it('rejects a click racing a cancellation before React commits and restores focus', async () => {
  await click(row);
  const answer = find('[data-answer=deny]');
  answer.focus();
  await act(async () => { push(); answer.click(); });
  expect(find('.decision-detail')).toBeNull();
  expect(document.activeElement).toBe(find('.decision-list'));
  expect(call).toHaveBeenCalledTimes(1);
});

it('blocks a click as the pane closes even if its card is still cached', async () => {
  await click(row);
  const answer = find('[data-answer=deny]');
  await act(async () => { shell(pane('b')); answer.click(); });
  expect(find('.decision-detail')).toBeNull();
  expect(call).toHaveBeenCalledTimes(1);
});

it('sends once across a reopen and never closes another selection on late completion', async () => {
  await click(row);
  let finish!: () => void;
  call.mockImplementationOnce(() => new Promise<void>((resolve) => { finish = resolve; }));
  await click('[data-answer=deny]');
  expect(find('.decision-hold').disabled).toBe(true);
  await click(row);
  await click(row);
  await click('[data-answer=deny]');
  await click('[data-pane-id=b] .review-decision');
  await act(async () => finish());
  expect(find('.decision-facts').textContent).toContain('b.md');
  expect(call.mock.calls.filter(([method]) => method !== 'cards')).toEqual([
    ['permissionAnswer', { paneId: 'a', requestId: 'a', allow: false }],
  ]);
});

it('keeps a refused permission unavailable and only shows the matching target', async () => {
  await act(async () => push(permission('old')));
  expect(host.textContent).not.toContain('old.md');
  call.mockResolvedValueOnce([{ ...permission('a'), canAllow: false, cannotAllow: '허용할 수 없음' }]);
  await click(row);
  expect(find('.decision-facts').textContent).toContain('허용할 수 없음');
  expect(find('[data-answer=allow]').disabled).toBe(true);
  expect(find('[data-answer=always]')).toBeNull();
});

it('shows the actual question and keeps a deferral local to that request', async () => {
  call.mockResolvedValueOnce([{ kind: 'questionnaire', requestId: 'a', count: 1, questions: [
    { header: '색', question: '어떤 색인가요?', multiSelect: false, options: [{ label: '파랑', description: '' }] },
  ] }]);
  await click(row);
  expect(find('.decision-facts').textContent).toContain('어떤 색인가요?');
  expect(find('.decision-facts').textContent).toContain(ko['review.answerEffect']);
  await click('.decision-hold');
  await click('[data-pane-id=b] .review-decision');
  await click('[data-answer=allow]');
  expect(call.mock.calls.filter(([method]) => method !== 'cards')).toEqual([
    ['permissionAnswer', { paneId: 'b', requestId: 'b', allow: true }],
  ]);
  expect(find(row).textContent).toContain(ko['review.held']);
});

it('rejects an answer racing a mirror disconnect', async () => {
  await click(row);
  const answer = find('[data-answer=allow]');
  await act(async () => {
    store.dispatch({ kind: 'shell', shell: {
      panes: [pane('a')], workspaces: [{ id: 'ws', mirror: true, server: 'remote' }],
      servers: [{ id: 'remote', connected: false }],
    } as unknown as ShellModel });
    answer.click();
  });
  expect(find('.decision-detail')).toBeNull();
  expect(call).toHaveBeenCalledTimes(1);
});

it('shares the in-flight lock with a reopened detail and the pane, including Defer', async () => {
  const services = { store, bridge: { call }, t: translator([ko]) } as unknown as AppServices;
  await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(Inbox), createElement('div', { id: 'original' }, createElement(Cards, { paneId: 'a' })))));
  await click(row);
  let finish!: () => void;
  call.mockImplementationOnce(() => new Promise<void>((resolve) => { finish = resolve; }));
  await click('.decision-detail [data-answer=allow]');
  await click(row);
  await click(row);
  for (const selector of ['.decision-hold', '.decision-detail [data-answer=deny]', '#original [data-answer=deny]']) {
    expect(find(selector).disabled).toBe(true);
    await click(selector);
  }
  expect(find('.decision-held')).toBeNull();
  expect(call.mock.calls.filter(([method]) => method !== 'cards')).toEqual([
    ['permissionAnswer', { paneId: 'a', requestId: 'a', allow: true }],
  ]);
  await act(async () => finish());
  expect(find('#original [data-answer=deny]').disabled).toBe(false);
  call.mockImplementationOnce(() => new Promise<void>((resolve) => { finish = resolve; }));
  await click('#original [data-answer=deny]');
  expect(find('.decision-hold').disabled).toBe(true);
  expect(find('.decision-detail [data-answer=allow]').disabled).toBe(true);
  await act(async () => finish());
});

it('keeps plan feedback when the host returns null and then publishes a draft error', async () => {
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  const plan = { kind: 'plan', requestId: 'a', count: 1, received: '', plan: '# 확인', actionsOnly: true, sending: false } as const;
  call.mockResolvedValueOnce([plan]);
  await click(row);
  await click('[data-answer=plan-revise-open]');
  const input = host.querySelector('textarea')!;
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(input, '다시 확인');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await click('[data-answer=plan-revise-send]');
  expect(call).toHaveBeenCalledWith('planAnswer', { paneId: 'a', requestId: 'a', decision: 'revise', feedback: '다시 확인' });
  await act(async () => push({ ...plan, error: '수정 실패' }));
  expect(host.querySelector('textarea')?.value).toBe('다시 확인');
  expect(find('[role=alert]').textContent).toBe('수정 실패');
  expect(find('[data-answer=plan-revise-send]').disabled).toBe(false);
  await act(async () => push());
  expect(find('.decision-detail')).toBeNull();
});

it('requires a new Enter press after picking the last radio answer', async () => {
  call.mockResolvedValueOnce([{ kind: 'questionnaire', requestId: 'a', count: 1, questions: [
    { header: '색', question: '색상', multiSelect: false, options: [{ label: '파랑', description: '' }] },
  ] }]);
  await click(row);
  find('[role=radio]').focus();
  await act(async () => enter(false));
  expect(document.activeElement).toBe(find('[data-answer=submit]'));
  await act(async () => enter(true));
  expect(call).toHaveBeenCalledTimes(1);
  document.activeElement!.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', bubbles: true }));
  await act(async () => enter(false));
  expect(call.mock.calls.map(([method]) => method)).toEqual(['cards', 'questionnaireAnswer']);
});

it('uses only the received time of this pane and request, with a first-seen fallback', async () => {
  const receive = (runId: string, id: string, receivedAt: string) => store.dispatch({ kind: 'permission', request: {
    runId, id, receivedAt, state: 'pending', canAllow: true, canAnswerQuestions: false, canAnswerPlan: false,
    toolUseId: '', toolName: 'Edit', inputJson: '{}', summary: '',
  } });
  const at = '2026-12-30T04:33:00Z';
  await act(async () => { receive('b', 'a', at); receive('a', 'other', at); receive('a', 'a', 'invalid'); });
  expect(find(row).textContent).toContain('처음 확인');
  await act(async () => receive('a', 'a', at));
  expect(find(row).textContent).toContain('요청 받음');
  expect(find(row).textContent).not.toContain('처음 확인');
  expect(find(row).textContent).toContain(new Date(at).toLocaleString([], { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' }));
});

it('keeps the original field and shows each permission detail only once', async () => {
  call.mockResolvedValueOnce([{ ...permission('a'), headline: '오타를 고칩니다', fields: [{ label: '파일', value: 'a.md', code: true }] }]);
  await click(row);
  const detail = find('.decision-detail');
  for (const word of ['a.md', '오타 수정', '한 번만 적용']) expect(detail.textContent?.split(word)).toHaveLength(2);
  expect(find('.card-field-code').textContent).toBe('a.md');
  expect(find('.decision-facts').textContent).toContain('한 번만 적용');
});

it('keeps the detail deferred across Enter repeats and reopens only on a fresh press', async () => {
  find(row).focus();
  await act(async () => enter(false));
  const hold = find('.decision-hold');
  hold.focus();
  await act(async () => enter(true));
  expect(document.activeElement).toBe(hold);
  hold.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', bubbles: true }));
  await act(async () => enter(false));
  expect(document.activeElement).toBe(find(row));
  await act(async () => enter(true));
  expect(find('.decision-detail')).toBeNull();
  expect(find('.decision-held')).not.toBeNull();
  expect(call.mock.calls).toEqual([['cards', { paneId: 'a' }]]);
  find(row).dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', bubbles: true }));
  await act(async () => enter(false));
  expect(document.activeElement).toBe(find('.decision-detail'));
  expect(call.mock.calls.map(([method]) => method)).toEqual(['cards', 'cards']);
});

it('still prevents repeated Enter on the original pane card and accepts a fresh press', async () => {
  const services = { store, bridge: { call }, t: translator([ko]) } as unknown as AppServices;
  await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
    createElement(Cards, { paneId: 'a' }))));
  const deny = find('[data-answer=deny]');
  deny.focus();
  await act(async () => enter(true));
  expect(call.mock.calls).toEqual([['cards', { paneId: 'a' }]]);
  deny.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', bubbles: true }));
  await act(async () => enter(false));
  expect(call.mock.calls[1]).toEqual(['permissionAnswer', { paneId: 'a', requestId: 'a', allow: false }]);
  expect(call).toHaveBeenCalledTimes(2);
});
