// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices, useStoreSelector } from '../app/context';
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
