// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import type { Card, PermissionCard } from '../cards/types';
import { translator } from '../i18n/locale';
import { ReviewPanel } from '../review/ReviewPanel';
import { setReviewOpen, setReviewQueue, type ReviewItem } from '../review/queue';
import { openReportBoxEvent } from '../shell/ReportBox';
import { WorkspaceHeader } from '../shell/Chrome';
import { ReviewEntry, Sidebar } from '../shell/Sidebar';
import type { AppSnapshot } from '../store/models';
import type { DashboardModel, ShellModel } from '../shell/types';
import { Store } from '../store/store';
import { Dashboard } from './Dashboard';

const model: DashboardModel = { subtitle: '', running: 1, waiting: 3, done: 5, workspaces: [], attention: 'unread' };
const live = { id: 'a', title: 'first', waiting: 3, pendingQuestions: 2, pendingPermissions: 1, pendingRequestId: 'req1' };
const result: ReviewItem = {
  id: 'merge', key: 'merge', paneId: 'child', kind: 'child', status: 'ready', title: 'files', agent: '', workspace: '',
  files: 1, added: 1, removed: 0, busy: false, canMerge: false, canCommitMerge: false, canPr: false,
};
const first: PermissionCard = {
  kind: 'permission', requestId: 'req1', title: 'one', tool: 'example', fields: [], canAllow: true, rawJson: '', inputJson: '',
  onceOnly: '', deny: 'No', allowOnce: 'Yes',
};
const next: Card = { kind: 'questionnaire', requestId: 'req2', count: 2, questions: [
  { header: 'two', question: 'Which?', multiSelect: false, options: [{ label: 'left', description: '' }] },
] };

let store: Store;
let root: ReturnType<typeof createRoot>;
const host = document.createElement('div');
const find = (selector: string) => document.querySelector<HTMLElement>(selector)!;
const button = (selector: string) => document.querySelector<HTMLButtonElement>(selector)!;
const click = (selector: string) => act(async () => { button(selector).click(); });
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
const shell = (pane = live) => store.dispatch({ kind: 'shell', shell: {
  panes: [
    pane, { id: 'bell', title: 'terminal', waiting: 0, attention: { kind: 'notify' } },
    ...Array.from({ length: 5 }, (_, n) => ({ id: 'child-' + n, waiting: 0, settled: true })),
  ],
  automationApprovals: 1, workspaces: [],
} as unknown as ShellModel });
const push = (...cards: Card[]) => store.dispatch({ kind: 'cards', paneId: 'a', cards });

beforeEach(async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  document.body.appendChild(host);
  root = createRoot(host);
  store = new Store();
  shell();
  call.mockReset().mockImplementation(async (method) => {
    if (method === 'cards') return [first];
    if (method === 'reviewQueue') return { items: [result], count: 1 };
    return true;
  });
  setReviewQueue({ items: [result], count: 1 });
  const services = { bridge: { call }, store, t: translator([ko]) } as unknown as AppServices;
  await act(async () => {
    root.render(createElement(ServicesContext.Provider, { value: services },
      createElement(Dashboard, { model, onUsage() {} }), createElement(ReviewEntry), createElement(ReviewPanel)));
  });
});

afterEach(() => {
  act(() => { root.unmount(); setReviewOpen(false); setReviewQueue({ items: [], count: 0 }); });
  host.remove();
  vi.unstubAllGlobals();
});

it('separates windows, decisions, reviews and automation approvals, and opens each original destination', async () => {
  const work = find('[data-testid="dashboard-work"]');
  expect(work.textContent).toContain('창 1개 · 답할 요청 3건');
  expect(work.textContent).toContain('질문 2건 · 권한 요청 1건');
  expect(work.querySelectorAll('.review-decision')).toHaveLength(1);
  expect(find('[data-testid="dashboard-attention"]').textContent).toBe(ko['attention.kind.notify'] + ' · terminal');
  expect(work.textContent).toContain('봇 실행 승인 1건');
  expect(work.textContent).toContain('검토할 결과 1건');
  expect(find('[data-testid="sidebar-answer-count"]').textContent).toBe('3');
  expect(find('[data-testid="sidebar-review-count"]').textContent).toBe('1');
  expect(find('[data-testid="sidebar-review"]').getAttribute('aria-label')).toContain('창 1개 · 답할 요청 3건 · 검토할 결과 1건');
  expect(call).not.toHaveBeenCalledWith('cards', expect.anything());
  const open = vi.fn();
  window.addEventListener(openReportBoxEvent, open, { once: true });
  await click('[data-testid="work-bot-approvals"]');
  expect(open).toHaveBeenCalledOnce();
  await click('.decision-open');
  expect(call).toHaveBeenCalledWith('selectSession', { id: 'a' });
  await click('[data-testid="work-results"]');
  const panel = find('[data-testid="review-panel"]');
  expect(panel.textContent).toContain('창 1개 · 답할 요청 3건');
  expect(panel.textContent).toContain('검토할 결과 1건');
  expect(panel.querySelectorAll('.review-row')).toHaveLength(1);
});

it('closes an answer when its shell ID changes even if the inactive pane sends no card push', async () => {
  await click('.review-decision');
  const old = button('[data-answer="deny"]');
  old.focus();
  await act(async () => shell({ ...live, pendingRequestId: 'req2', waiting: 2, pendingPermissions: 0 }));
  expect(find('.work-summary').textContent).toBe('창 1개 · 답할 요청 2건');
  // MC-585: the figure counts the rows it leaves, not the requests in them; MC-608: with the bot approval and the result beside them.
  expect(find('[data-testid="dashboard-stat-waiting"] .dashboard-tile-count').textContent).toBe('3');
  expect(find('.decision-count').textContent).toBe('질문 2건');
  expect(button('.review-decision').getAttribute('aria-expanded')).toBe('false');
  expect(document.activeElement).toBe(find('.decision-list'));
  expect(find('[data-answer]')).toBeNull();
  old.click();
  expect(call.mock.calls.map(([key]) => key)).toEqual(['cards']);
  call.mockResolvedValueOnce([next]);
  await click('.review-decision');
  expect(find('[data-request-id="req2"]')).not.toBeNull();
});

it('does not let a push of the next card inherit the selected answer or its keyboard focus', async () => {
  await click('[data-testid="sidebar-review"]');
  await click('.review-waiting .review-decision');
  button('[data-answer="deny"]').focus();
  await act(async () => push(next));
  expect(find('[data-answer]')).toBeNull();
  expect(document.activeElement?.getAttribute('data-testid')).toBe('review-refresh');
  expect(button('.review-waiting .review-decision').getAttribute('aria-expanded')).toBe('false');
  expect(call.mock.calls.map(([key]) => key)).toEqual(['reviewQueue', 'cards']);
});

it('keeps cached buttons disabled until a live card for the selected request arrives and ignores late reads', async () => {
  await act(async () => push({ ...first, requestId: 'older' }));
  let finish!: (cards: Card[]) => void;
  call.mockImplementationOnce(() => new Promise((resolve) => { finish = resolve; }));
  await click('.review-decision');
  expect(find('[data-answer]')).toBeNull();
  expect(find('.decision-message').textContent).toBe(ko['myWork.checking']);
  await act(async () => push(first));
  await act(async () => finish([next]));
  expect(find('[data-request-id="req1"]')).not.toBeNull();
  await click('[data-answer="deny"]');
  expect(call).toHaveBeenCalledWith('permissionAnswer', { paneId: 'a', requestId: 'req1', allow: false });
});

it('does not offer an old approval when fetching the current card fails', async () => {
  await act(async () => push(first));
  call.mockRejectedValueOnce(new Error('offline'));
  await click('.review-decision');
  expect(find('[data-answer]')).toBeNull();
  expect(find('.decision-message').textContent).toBe(ko['myWork.desk.unavailable']);
  expect(button('.decision-open')).toBeTruthy();
});

it('withdraws an offline mirror’s open card, keeps local decisions, and does not reopen on reconnect', async () => {
  const mirror = (connected: boolean, local: boolean) => store.dispatch({ kind: 'shell', shell: {
    workspaces: [{ id: 'remote', mirror: true, local: false, server: 'mac' }, { id: 'here', local: true }],
    servers: [{ id: 'mac', connected }],
    panes: [{ ...live, workspaceId: 'remote' }, ...(local ? [{ id: 'local', workspaceId: 'here', title: 'here', pendingQuestions: 1 }] : [])],
  } as unknown as ShellModel });
  await act(async () => { setReviewQueue({ items: [], count: 0 }); mirror(true, false); });
  await click('.review-decision');
  expect(find('[data-answer]')).not.toBeNull();
  await act(async () => mirror(false, false));
  expect(find('[data-answer]')).toBeNull();
  expect(find('.work-summary').textContent).toBe(ko['myWork.checking']);
  expect(find('[data-testid="sidebar-answer-count"]')).toBeNull();
  expect(find('[data-testid="dashboard-stat-waiting"] .dashboard-tile-count').textContent).toBe('…');
  await act(async () => mirror(false, true));
  expect(find('.work-summary').textContent).toBe('창 1개 · 답할 요청 1건 · ' + ko['myWork.checking']);
  expect(find('.decision-row').dataset.paneId).toBe('local');
  expect(find('[data-testid="sidebar-answer-count"]').textContent).toBe('1');
  await act(async () => mirror(true, true));
  expect(find('.work-summary').textContent).toBe('창 2개 · 답할 요청 4건');
  expect(find('[data-answer]')).toBeNull();
  expect(call.mock.calls.map(([key]) => key)).toEqual(['cards']);
});

it('never reports an empty offline mirror as settled, but ignores unrelated saved servers', async () => {
  const render = (mirror: boolean) => store.dispatch({ kind: 'shell', shell: {
    workspaces: mirror ? [{ id: 'remote', mirror, local: false, server: 'mac' }] : [],
    servers: [{ id: 'mac', connected: false }], panes: [],
  } as unknown as ShellModel });
  await act(async () => { setReviewQueue({ items: [], count: 0 }); render(true); });
  expect(find('.work-summary').textContent).toBe(ko['myWork.checking']);
  expect(find('[data-testid="sidebar-review"]').getAttribute('aria-label')).toContain(ko['myWork.checking']);
  expect(find('[data-testid="sidebar-answer-count"]')).toBeNull();
  await act(async () => render(false));
  await click('[data-testid="dashboard-stat-waiting"]');
  expect(find('.work-summary').textContent).toBe(ko['myWork.empty']);
});

it('removes three offline decisions from all badges and opens the local notification that was clicked', async () => {
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  const counts = { questions: 2, permissions: 1, errors: 0, running: 0, done: 0, stopped: 0, idle: 0 };
  const local = { ...counts, questions: 1, permissions: 0, running: 2 };
  const entry = { ...local, questions: 3, permissions: 1 };
  const workspaces = [
    { id: 'remote', name: 'Mirror', path: '', mirror: true, local: false, server: 'mac', counts, expanded: false },
    { id: 'here', name: 'Local', path: '', local: true, counts: local, expanded: false },
  ];
  const render = (connected: boolean) => store.dispatch({ kind: 'shell', shell: {
    workspaces, entry, dashboard: model, servers: [{ id: 'mac', connected, title: 'Mac' }],
    status: { machine: '', panes: '5개 실행 창' },
    panes: [
      { ...live, workspaceId: 'remote', attention: { kind: 'approval' } },
      { id: 'far-bell', workspaceId: 'remote', title: 'far', attention: { kind: 'bell' } },
      { id: 'local', workspaceId: 'here', title: 'local', pendingQuestions: 1, attention: { kind: 'question' } },
      { id: 'terminal', workspaceId: 'here', title: 'shell', attention: { kind: 'notify' } },
      { id: 'setup', workspaceId: 'here', title: 'setup', attention: { kind: 'setupFailed' } },
    ],
  } as unknown as ShellModel });
  const services = { bridge: { call }, store, t: translator([ko]) } as unknown as AppServices;
  const header = { id: 'remote', name: 'Mirror', path: '', filesEnabled: false, filesHelp: '', workMapEnabled: false, workMapHelp: '' };
  await act(async () => {
    store.dispatch({ kind: 'snapshot', snapshot: { workspaces: [], sessions: [], theme: 'dark' } as unknown as AppSnapshot });
    render(true);
    root.render(createElement(ServicesContext.Provider, { value: services },
      createElement(Dashboard, { model, onUsage() {} }), createElement(Sidebar), createElement(WorkspaceHeader, { counts, header, layoutMode: 'tabs' })));
  });
  const wait = (scope: string) => find(scope + ' [data-count-tone="wait"] .status-count-number')?.textContent;
  const total = '[data-testid="sidebar-dashboard"]';
  const remote = '[data-workspace-id="remote"]';
  const here = '[data-workspace-id="here"]';
  expect(wait(total)).toBe('4');
  expect(wait(remote)).toBe('3');
  expect(wait('.workspace-header')).toBe('3');
  await act(async () => render(false));
  expect(wait(total)).toBe('1');
  expect(wait(remote)).toBeUndefined();
  expect(wait(here)).toBe('1');
  expect(wait('.workspace-header')).toBeUndefined();
  // MC-608: the row says what 지금 lists as under way.
  expect(find(total + ' [data-testid="status-running"]').textContent).toBe('0개 실행 중');
  expect(find('[data-testid="sidebar-answer-count"]').textContent).toBe('1');
  expect([...host.querySelectorAll<HTMLElement>('.dashboard-attention')].map((item) => item.dataset.paneId)).toEqual(['terminal', 'setup']);
  await click('.dashboard-attention[data-pane-id="setup"]');
  await click('.dashboard-attention[data-pane-id="terminal"]');
  expect(call.mock.calls.filter(([name]) => name === 'selectSession')).toEqual([
    ['selectSession', { id: 'setup' }], ['selectSession', { id: 'terminal' }],
  ]);
  expect(call.mock.calls.some(([name]) => name === 'attentionNext')).toBe(false);
  await act(async () => render(true));
  expect(wait(total)).toBe('4');
  expect(wait(remote)).toBe('3');
  expect(wait('.workspace-header')).toBe('3');
});
