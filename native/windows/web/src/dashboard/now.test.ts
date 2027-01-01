// @vitest-environment jsdom
// MC-585: where each pane and loop stands (nowGroups), 작업 현황 by state, and the sidebar's 지금 list that folds.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import type { LoopRecord } from '../loops/types';
import { closeLoopDetailEvent, openLoopDetailEvent } from '../loops/events';
import { NowList } from '../shell/NowList';
import { openBotBoardEvent } from '../shell/botOpen';
import { openReportBoxEvent } from '../shell/ReportBox';
import { Shell } from '../shell/Shell';
import { Sidebar } from '../shell/Sidebar';
import type { DashboardModel, PaneInfo, ShellModel } from '../shell/types';
import { setReviewOpen, setReviewQueue, type ReviewQueue } from '../review/queue';
import type { AppSnapshot } from '../store/models';
import { Store } from '../store/store';
import { Composer } from '../composer/Composer';
import type { ComposerState } from '../composer/types';
import { newPendingRequest } from '../pending/requests';
import { Dashboard } from './Dashboard';
import { nowCounts, nowGroups, type SeenFailures } from './nowGroups';
import { useWatchFailures } from './seenFailures';

const pane = (id: string, over: Partial<PaneInfo> = {}): PaneInfo => ({
  id, workspaceId: 'here', title: 'title ' + id, help: '', kind: 'claude', provider: 'claude', agentLabel: 'Claude', beta: false, tone: 'idle', word: '',
  settled: true, meta: '', tabMark: false, waiting: 0, dashMeta: '', activityError: false, ...over,
});
const loop = (id: string, paneId: string, over: Partial<LoopRecord> = {}) => ({
  id, paneId, workspaceId: 'here', title: 'loop ' + id, goal: '', state: 'running', phase: 'building', criteria: [], limits: { maxIterations: 5, maxMinutes: 60 },
  iterations: [], guard: { flags: [] }, costUsd: 0, startedAt: '2026-12-31T00:00:00Z', ...over,
}) as unknown as LoopRecord;
const busy = (id: string, since: number, over: Partial<PaneInfo> = {}) =>
  pane(id, { tone: 'run', settled: false, now: { line: 'step two', done: 1, total: 3, clock: '2:05', since }, ...over });

const panes = [
  busy('early', 100), busy('late', 200, { now: { line: 'reads a file', done: 0, total: 0, clock: '0:10', since: 200 } }),
  pane('asks', { tone: 'wait', pendingQuestions: 2, waiting: 2 }), pane('failed', { tone: 'err', failedAt: 50 }),
  pane('ended', { tone: 'done' }), pane('older', { tone: 'done' }), pane('rests'), pane('files', { kind: 'files' }),
  pane('between'), pane('halted', { tone: 'done' }), busy('far', 300, { workspaceId: 'away' }),
];
const model: DashboardModel = {
  subtitle: '', running: 2, waiting: 1, done: 2, attention: '',
  workspaces: [{ id: 'here', name: 'Here', path: '/here', local: true, rows: panes.slice(0, 10).map((entry) => entry.id) }],
  steps: { early: [{ text: '1. step one', tone: 'done' }, { text: '2. step two', tone: 'run' }, { text: '3. step three', tone: 'idle' }] },
  ended: [{ id: 'older', at: 10, age: '3시간 전' }, { id: 'ended', at: 20, age: '방금', result: 'It passed.' }, { id: 'failed', at: 50, age: '1분 전', result: 'exit 1' }],
} as unknown as DashboardModel;
const shell = (over: Partial<ShellModel> = {}) => ({
  workspaces: [{ id: 'here', name: 'Here', local: true }, { id: 'away', name: 'Away', local: false, mirror: true, server: 'mac' }],
  servers: [{ id: 'mac', connected: false }], bots: [{ id: 'late', handle: 'late', workspaceId: 'here', instructed: true }, { id: 'early', handle: 'early', workspaceId: 'here' }],
  panes, dashboard: model, ...over,
}) as unknown as ShellModel;
const loops = [loop('round', 'between'), loop('stopped', 'halted', { state: 'paused' }), loop('alone', 'gone', { startedAt: '1970-01-01T00:00:00.050Z' }), loop('past', 'rests', { state: 'passed' } as Partial<LoopRecord>)];
const keys = (rows: readonly { key?: string; id?: string }[]) => rows.map((row) => row.key ?? row.id);

describe('nowGroups', () => {
  const groups = (seen: SeenFailures = {}) => nowGroups(shell(), loops, seen);

  it('puts each pane in one place, a loop’s pane where its loop is, and counts the rows', () => {
    const found = groups();
    expect(keys(found.waiting)).toEqual(['asks']);
    expect(keys(found.stuck)).toEqual(['halted', 'failed']);
    // The newest work first; a loop without its pane still runs.
    expect(keys(found.running)).toEqual(['between', 'late', 'early', 'loop:alone']);
    expect(keys(found.ended)).toEqual(['ended', 'older']);
    // Another computer out of reach: what it said last is not under way.
    expect(keys(found.rest)).toEqual(['rests', 'far']);
    expect(nowCounts(found)).toEqual({ check: 3, running: 4, ended: 2, rest: 2 });
  });

  it('keeps a terminal that failed today among the panes at rest, which the words say of terminals (MC-608)', () => {
    // As running_now.rs sends it: a terminal gets no `failedAt` and no place among what ended today.
    const found = nowGroups(shell({ panes: [pane('term', { kind: 'shell', tone: 'err' })] }), [], {});
    expect(keys(found.rest)).toEqual(['term']);
    expect(ko['dashboard.rest.note']).toContain('터미널');
    expect(ko['tooltip.dashboard.tileRest']).toContain('터미널');
  });

  it('leaves a failure that was looked at among what ended, until the pane fails again', () => {
    expect(keys(groups({ failed: 50 }).stuck)).toEqual(['halted']);
    expect(keys(groups({ failed: 50 }).ended)).toEqual(['failed', 'ended', 'older']);
    expect(keys(groups({ failed: 49 }).stuck)).toEqual(['halted', 'failed']);
  });

  it('holds nothing before the first frame', () => {
    expect(nowCounts(nowGroups(null, [], {}))).toEqual({ check: 0, running: 0, ended: 0, rest: 0 });
  });
});

let store: Store;
let root: ReturnType<typeof createRoot>;
let host: HTMLDivElement;
const kept = new Map<string, string>();
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
const all = (selector: string) => [...host.querySelectorAll<HTMLElement>(selector)];
const id = (testId: string) => host.querySelector<HTMLElement>(`[data-testid="${testId}"]`);
const click = (element: HTMLElement | null | undefined) => act(async () => { element!.click(); });
/** What the clicks asked the host for (the page reads the review queue by itself). */
const asked = () => call.mock.calls.map(([method]) => method).filter((method) => method !== 'reviewQueue');
const rowKeys = (testId: string) => all(`[data-testid="${testId}"]`).map((row) => row.dataset.key);

const show = async (...parts: ReturnType<typeof createElement>[]) => {
  const services = { bridge: { call }, store, t: translator([ko]) } as unknown as AppServices;
  await act(async () => { root.render(createElement(ServicesContext.Provider, { value: services }, ...parts)); });
};
const put = (over: Partial<ShellModel> = {}, list: readonly LoopRecord[] = loops) => {
  store.dispatch({ kind: 'shell', shell: shell(over) });
  store.dispatch({ kind: 'loops', enabled: true, loops: list, rev: (store.getState().loops.rev ?? 0) + 1 } as Parameters<Store['dispatch']>[0]);
};

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('localStorage', { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => { kept.set(key, value); } });
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  store = new Store();
  call.mockReset().mockResolvedValue(true);
  put();
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  kept.clear();
  setReviewOpen(false);
  setReviewQueue({ items: [], count: 0 });
  vi.unstubAllGlobals();
});

describe('작업 현황 by state', () => {
  const page = () => show(createElement(Dashboard, { model, onUsage() {} }));

  it('opens the folder card in its pane from both lists, once per list even while running', async () => {
    put({ panes: [busy('folder', 100, { tone: 'wait', waiting: 1, pendingRepoConfig: true })] }, []);
    await show(createElement(Dashboard, { model, onUsage() {} }), createElement(NowList));
    expect(rowKeys('sidebar-now-row')).toEqual(['folder']);
    expect(all('.review-decision')).toHaveLength(1);
    expect(all('.review-decision')[0]!.textContent).toContain(ko['repoConfig.title']);
    expect(id('dashboard-stat-running')!.querySelector('.dashboard-tile-count')!.textContent).toBe('0');
    await click(all('.review-decision')[0]);
    expect(asked()).toEqual(['hideDashboard', 'selectSession']);
    expect(call).toHaveBeenLastCalledWith('selectSession', { id: 'folder' });
    call.mockClear();
    await click(id('sidebar-now-row'));
    expect(call).toHaveBeenCalledWith('selectSession', { id: 'folder' });
    await act(async () => put({ panes: [busy('folder', 100)] }, []));
    expect(all('.review-decision')).toHaveLength(0);
    expect(rowKeys('sidebar-now-row')).toEqual(['folder']);
  });

  it('opens on the work by state, folds the panes at rest, and shows only the figure’s rows when it is pressed', async () => {
    await page();
    expect(all('.dashboard-tile-count').map((count) => count.textContent)).toEqual(['3', '4', '2', '2']);
    expect(rowKeys('now-stuck-row')).toEqual(['halted', 'failed']);
    expect(rowKeys('now-running-row')).toEqual(['between', 'late', 'early', 'loop:alone']);
    expect(rowKeys('now-ended-row')).toEqual(['ended', 'older']);
    expect(rowKeys('now-rest-row')).toEqual([]);
    expect(all('[data-testid="dashboard-workspace"]')).toHaveLength(0);
    await click(id('now-rest')!.querySelector('button'));
    expect(rowKeys('now-rest-row')).toEqual(['rests', 'far']);

    await click(id('dashboard-stat-done'));
    expect(id('dashboard-stat-done')!.getAttribute('aria-pressed')).toBe('true');
    expect(rowKeys('now-ended-row')).toEqual(['ended', 'older']);
    expect(id('dashboard-work')).toBeNull();
    expect(id('now-running')).toBeNull();
    expect(id('now-rest')).toBeNull();
    await click(id('dashboard-stat-waiting'));
    expect(id('dashboard-work')!.querySelectorAll('.decision-row')).toHaveLength(1);
    expect(id('now-ended')).toBeNull();
    await click(id('dashboard-stat-waiting'));
    expect(id('now-running')).not.toBeNull();
    expect(id('now-ended')).not.toBeNull();
  });

  it('counts the bot approvals and the results to review it lists, and says no request waits only when nothing does (MC-608)', async () => {
    const quiet = { panes: [], servers: [], workspaces: [{ id: 'here', name: 'Here', local: true }] } as unknown as Partial<ShellModel>;
    const figure = () => id('dashboard-stat-waiting')!.querySelector('.dashboard-tile-count')!.textContent;
    put({ ...quiet, automationApprovals: 2 }, []);
    await page();
    expect(figure()).toBe('2');
    expect(id('dashboard-stat-waiting')!.className).not.toContain('zero');
    expect(id('dashboard-work')!.textContent).toContain('봇 실행 승인 2건');
    expect(id('dashboard-work')!.textContent).not.toContain(ko['myWork.empty']);
    await act(async () => setReviewQueue({ items: [], count: 3 } as ReviewQueue));
    expect(figure()).toBe('5');
    await click(id('dashboard-stat-waiting'));
    expect(id('dashboard-work')!.textContent).toContain('검토할 결과 3건');
    await act(async () => { put(quiet, []); setReviewQueue({ items: [], count: 0 }); });
    expect(figure()).toBe('0');
    expect(id('dashboard-work')!.textContent).toContain(ko['myWork.empty']);
  });

  it('says why a row needs a look, and what ended with what', async () => {
    await page();
    const stuck = all('[data-testid="now-stuck-row"]');
    expect(stuck[0]!.textContent).toContain(ko['loop.ui.state.paused']);
    expect(stuck[1]!.textContent).toContain('exit 1');
    expect(stuck[1]!.textContent).toContain(ko['session.state.error'] + ' · 1분 전');
    expect(all('[data-testid="now-ended-row"]')[0]!.textContent).toContain('It passed.');
  });

  it('unfolds the steps of a run, opens the pane of one without steps, and stops only a pane no loop drives', async () => {
    await page();
    const row = (key: string) => all('[data-testid="now-running-row"]').find((entry) => entry.dataset.key === key)!;
    const main = (key: string) => row(key).querySelector<HTMLElement>('.now-main');
    expect(row('early').textContent).toContain('1/3');
    expect(row('early').querySelector('.now-steps')).toBeNull();
    await click(main('early'));
    expect([...row('early').querySelectorAll('.now-steps > li')].map((step) => step.textContent)).toEqual(['1. step one', '2. step two', '3. step three']);
    expect(row('early').querySelector('[aria-current="step"]')!.textContent).toBe('2. step two');
    expect(asked()).toEqual([]);
    await click(main('early'));
    expect(row('early').querySelector('.now-steps')).toBeNull();

    await click(main('late'));
    expect(asked()).toEqual(['hideDashboard', 'selectSession']);
    expect(call).toHaveBeenCalledWith('selectSession', { id: 'late' });
    call.mockClear();
    await click(row('early').querySelector<HTMLElement>('[data-testid="now-stop"]'));
    expect(call).toHaveBeenCalledWith('stop', { paneId: 'early' });
    expect(row('between').querySelector('[data-testid="now-stop"]')).toBeNull();
    expect(row('loop:alone').querySelector('[data-testid="now-stop"]')).toBeNull();
    // A bot with work of its own is named; a pane that only has a bot's name is not.
    expect(row('late').querySelector('.now-kind')!.textContent).toBe(ko['transcript.source.bot']);
    expect(row('early').querySelector('.now-kind')).toBeNull();
    expect(row('between').querySelector('.now-kind')!.textContent).toBe(ko['transcript.source.loop']);
  });

  it('keeps the way of grouping, and a figure pressed by workspace goes to its rows without changing it', async () => {
    await page();
    await click(id('dashboard-by-workspace'));
    expect(all('[data-testid="dashboard-workspace"]')).toHaveLength(1);
    expect(id('now-running')).toBeNull();
    await click(id('dashboard-stat-running'));
    expect(rowKeys('now-running-row')).toHaveLength(4);
    expect(id('now-ended')).toBeNull();
    act(() => root.unmount());
    root = createRoot(host);
    await page();
    expect(id('dashboard-by-workspace')!.getAttribute('aria-pressed')).toBe('true');
    expect(all('[data-testid="dashboard-workspace"]')).toHaveLength(1);
  });

  it('says that nothing is under way, and leaves out the parts without rows', async () => {
    put({ panes: [pane('rests')], servers: [], workspaces: [{ id: 'here', name: 'Here', local: true }] } as unknown as Partial<ShellModel>, []);
    await page();
    expect(id('now-running')!.textContent).toContain(ko['dashboard.running.none']);
    expect(id('dashboard-work')).toBeNull();
    expect(id('now-ended')).toBeNull();
    await click(id('dashboard-stat-done'));
    expect(id('now-ended')!.textContent).toContain(ko['dashboard.ended.none']);
  });
});

describe('지금 in the sidebar', () => {
  const list = () => show(createElement(NowList));

  it('lists what needs the person before what runs, five at most, and folds to its counts for good', async () => {
    await list();
    expect(rowKeys('sidebar-now-row')).toEqual(['asks', 'halted', 'failed', 'between', 'late']);
    expect(id('sidebar-now-more')!.textContent).toBe('2개 더 · 작업 현황에서 보기');
    const head = id('sidebar-now-fold')!;
    expect(head.getAttribute('aria-label')).toContain('진행 중 4');
    expect(head.getAttribute('aria-label')).toContain('확인 필요 3');
    await click(head);
    expect(head.getAttribute('aria-expanded')).toBe('false');
    expect(rowKeys('sidebar-now-row')).toEqual([]);
    expect(head.getAttribute('aria-label')).toContain('진행 중 4');
    act(() => root.unmount());
    root = createRoot(host);
    await list();
    expect(rowKeys('sidebar-now-row')).toEqual([]);
    await click(id('sidebar-now-fold'));
    expect(rowKeys('sidebar-now-row')).toHaveLength(5);
  });

  it('lists and counts the bot approvals and the results to review as 작업 현황 does (MC-608)', async () => {
    put({ panes: [busy('early', 100), pane('asks', { tone: 'wait', pendingQuestions: 1, waiting: 1 })], automationApprovals: 2 }, []);
    setReviewQueue({ items: [], count: 3 } as ReviewQueue);
    const opened = vi.fn();
    window.addEventListener(openReportBoxEvent, opened, { once: true });
    await show(createElement(Dashboard, { model, onUsage() {} }), createElement(NowList));
    expect(rowKeys('sidebar-now-row')).toEqual(['asks', 'approvals', 'results', 'early']);
    expect(id('dashboard-stat-waiting')!.querySelector('.dashboard-tile-count')!.textContent).toBe('6');
    await click(id('sidebar-now-fold'));
    expect(id('sidebar-now-fold')!.getAttribute('aria-label')).toContain('확인 필요 6');
    await click(id('sidebar-now-fold'));
    expect(all('[data-key="approvals"]')[0]!.textContent).toBe('봇 실행 승인 2건');
    await click(all('[data-key="approvals"]')[0]);
    expect(opened).toHaveBeenCalledOnce();
  });

  it('says on the 작업 현황 row as many running as it lists, without a pane that waits for the person (MC-608)', async () => {
    vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
    store.dispatch({ kind: 'snapshot', snapshot: { workspaces: [], sessions: [], theme: 'dark' } as unknown as AppSnapshot });
    const counts = { questions: 1, permissions: 0, errors: 0, running: 1, done: 0, stopped: 0, idle: 0 };
    const over = {
      workspaces: [{ id: 'here', name: 'Here', path: '/here', local: true, expanded: false, counts }], servers: [], entry: counts,
      status: { machine: '', panes: '3개 실행 창' }, panes: [busy('early', 100), busy('asks', 200, { tone: 'wait', pendingQuestions: 1, waiting: 1 }), pane('between')],
    } as unknown as Partial<ShellModel>;
    put(over, []);
    await show(createElement(Sidebar));
    expect(id('status-running')!.textContent).toBe('1개 실행 중');
    expect(id('sidebar-now-fold')!.getAttribute('aria-label')).toContain('진행 중 1');
    // A loop's pane stands still between two rounds; the loop runs.
    await act(async () => put(over, [loop('round', 'between')]));
    expect(id('status-running')!.textContent).toBe('2개 실행 중');
    expect(id('sidebar-now-fold')!.getAttribute('aria-label')).toContain('진행 중 2');
  });

  it('shows the step and the clock as they move, and goes away with the last row', async () => {
    put({ panes: [busy('early', 100)] }, []);
    await list();
    expect(id('sidebar-now-row')!.textContent).toBe('title early2:05Here · 1/3 step two');
    await act(async () => put({ panes: [busy('early', 100, { now: { line: 'step three', done: 2, total: 3, clock: '2:06', since: 100 } })] }, []));
    expect(id('sidebar-now-row')!.textContent).toBe('title early2:06Here · 2/3 step three');
    await act(async () => put({ panes: [pane('early')] }, []));
    expect(id('sidebar-now')).toBeNull();
  });

  it('goes to the pane, to a paused loop’s page, and to 작업 현황 for the rest', async () => {
    const opened = vi.fn();
    window.addEventListener(openLoopDetailEvent, opened);
    window.addEventListener(closeLoopDetailEvent, opened);
    try {
      await list();
      await click(all('[data-key="halted"]')[0]);
      expect(opened.mock.calls.map(([event]) => (event as CustomEvent).detail)).toEqual(['stopped']);
      expect(call).not.toHaveBeenCalled();
      await click(all('[data-key="late"]')[0]);
      expect(call).toHaveBeenCalledWith('selectSession', { id: 'late' });
      await click(id('sidebar-now-more'));
      expect(call.mock.calls.at(-1)![0]).toBe('showDashboard');
    } finally {
      window.removeEventListener(openLoopDetailEvent, opened);
      window.removeEventListener(closeLoopDetailEvent, opened);
    }
  });
});

describe('작업 현황 asked for from 지금 (MC-608)', () => {
  const many = Array.from({ length: 7 }, (_, n) => busy('p' + n, n));
  const counts = { questions: 0, permissions: 0, errors: 0, running: 7, done: 0, stopped: 0, idle: 0 };
  const frame = (dashboard: boolean) => put({
    panes: many, servers: [], entry: counts, workspaces: [{ id: 'here', name: 'Here', path: '/here', local: true, expanded: false, counts }],
    status: { machine: '', panes: '7개 실행 창' }, dashboard: dashboard ? { ...model, workspaces: [] } : undefined,
  } as unknown as Partial<ShellModel>, [loop('open', 'gone', { state: 'passed' } as Partial<LoopRecord>)]);

  it.each([['a loop', false], ['a loop over 작업 현황', true], ['봇 현황', false], ['봇 현황 over 작업 현황', true]])('comes in front of %s', async (name, beneath) => {
    vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
    vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
    store.dispatch({ kind: 'snapshot', snapshot: {
      activeWorkspaceId: 'here', activeSessionId: null, workspaces: [{ id: 'here', name: 'Here', path: '/here' }], sessions: [], sidebarCollapsed: false, sidebarWidth: 260, layout: 'columns', theme: 'dark',
    } as unknown as AppSnapshot });
    frame(beneath);
    // The host answers with a frame that shows 작업 현황.
    call.mockImplementation(async (method) => { if (method === 'showDashboard') frame(true); return null; });
    await show(createElement(Shell));
    await act(async () => { window.dispatchEvent(name.startsWith('a loop') ? new CustomEvent(openLoopDetailEvent, { detail: 'open' }) : new Event(openBotBoardEvent)); });
    expect(id('dashboard')).toBeNull();
    await click(id('sidebar-now-more'));
    expect(asked()).toContain('showDashboard');
    expect(id('dashboard')).not.toBeNull();
    // 작업 현황's own row does the same, and turns it off only while it is in front.
    await act(async () => { window.dispatchEvent(new CustomEvent(openLoopDetailEvent, { detail: 'open' })); });
    call.mockClear();
    await click(id('sidebar-dashboard'));
    expect(asked()).toEqual(['showDashboard']);
    expect(id('dashboard')).not.toBeNull();
    await click(id('sidebar-dashboard'));
    expect(asked()).toEqual(['showDashboard', 'hideDashboard']);
  });
});

describe('a failure looked at', () => {
  function Watch({ covered }: { covered: boolean }) { useWatchFailures(covered); return null; }
  const front = (dashboard: boolean) => {
    store.dispatch({ kind: 'snapshot', snapshot: { workspaces: [], sessions: [], activeSessionId: 'failed', theme: 'dark' } as unknown as AppSnapshot });
    put({ panes: [pane('failed', { tone: 'err', failedAt: 50 })], dashboard: dashboard ? model : null } as Partial<ShellModel>, []);
  };

  it('stays in the list while 작업 현황 or a loop covers its pane, and leaves it once the pane is in front', async () => {
    front(true);
    await show(createElement(Watch, { covered: false }), createElement(NowList));
    expect(rowKeys('sidebar-now-row')).toEqual(['failed']);
    await show(createElement(Watch, { covered: true }), createElement(NowList));
    await act(async () => front(false));
    expect(rowKeys('sidebar-now-row')).toEqual(['failed']);
    await show(createElement(Watch, { covered: false }), createElement(NowList));
    expect(rowKeys('sidebar-now-row')).toEqual([]);
    expect(JSON.parse(kept.get('mighty.now.seenFailures')!)).toEqual({ failed: 50 });
    const update = (failedAt: number) => put({ panes: [pane('failed', { tone: 'err', failedAt, activity: 'verification complete' })] }, []);
    await act(async () => update(50));
    expect(rowKeys('sidebar-now-row')).toEqual([]);
    await act(async () => update(60));
    expect(rowKeys('sidebar-now-row')).toEqual(['failed']);
  });
});

describe('parallel work views', () => {
  const page = () => show(createElement(Dashboard, { model, onUsage() {} }));
  const snapshot = (sessions: object[]) => store.dispatch({ kind: 'snapshot', snapshot: {
    workspaces: [], sessions: sessions.map(s => ({ workspaceId: 'here', kind: 'claude', logs: [], draft: '', ...s })),
  } as unknown as AppSnapshot });

  it('keeps a delegated pane selected across views and opens only that pane', async () => {
    snapshot([{ id: 'root' }, { id: 'sub', parentSessionId: 'root' }, { id: 'far', workspaceId: 'away', parentSessionId: 'root' }]);
    put({ panes: [busy('root', 200), busy('sub', 100), busy('far', 300, { workspaceId: 'away' })] }, [loop('one','root')]);
    await page();
    await click(id('dashboard-by-map'));
    expect(all('.job-node')).toHaveLength(2);
    expect(all('.job-view')[0]!.textContent).toContain('루프 1개 · 에이전트 2개 작업 중');
    await click(all('.job-branches button')[0]);
    await click(id('dashboard-by-time'));
    expect(all('.job-span[aria-pressed=true]')[0]!.getAttribute('aria-label')).toContain('title sub');
    await click(all('.job-span')[0]);
    await click(id('dashboard-by-map'));
    expect(all('.job-detail h3')[0]!.textContent).toBe('title root');
    await click(all('.job-branches button')[0]);
    await click(all('.job-detail button')[0]);
    expect(call).toHaveBeenLastCalledWith('selectSession', { id: 'sub' });
  });

  it('highlights the selected ancestry and opens the parent for results without inferring delivery', async () => {
    snapshot([{ id: 'root' }, { id: 'sub', parentSessionId: 'root' }, { id: 'leaf', parentSessionId: 'sub' }]);
    put({ panes: [busy('root', 300), busy('sub', 200), pane('leaf', { tone: 'done' })] }, [loop('one', 'root')]);
    await page();
    await click(id('dashboard-by-map'));
    expect(all('.job-results')[0]?.textContent).toContain('완료 1개 · 미완료 1개');
    expect(all('.job-results')[0]?.textContent).toContain(ko['dashboard.reportNote']);
    await click(all('.job-branches .job-node')[1]);
    expect(all('.job-branches [data-path=true]')).toHaveLength(2);
    await click(all('.job-ancestor')[0]);
    expect(all('.job-detail h3')[0]?.textContent).toBe('title sub');
    await click(all('.job-results button')[0]);
    expect(call).toHaveBeenLastCalledWith('selectSession', { id: 'root' });
  });

  it('reveals the selected job beyond the first 80 on each visit without following timer ticks', async () => {
    const title = '검사 90';
    const children = Array.from({ length: 91 }, (_, i) => pane('check' + i, {
      title: '검사 ' + i, tone: 'done', provider: 'codex', agentLabel: 'Codex',
    }));
    const group = [busy('root', 200), ...['a', 'b', 'c', 'd'].map(key => busy(key, 100)), ...children];
    const runTiming = { startedAt: '2026-01-01T00:00:00Z', finishedAt: '2026-01-01T00:00:01Z' };
    snapshot(group.map(({ id }) => ({ id, parentSessionId: id === 'root' ? undefined : 'root', runTiming })));
    put({ panes: [...group, busy('single', 300)] }, []);
    await page();
    await click(id('dashboard-by-all'));
    expect(all('.job-line')).toHaveLength(80);
    await click(all('.job-head button').find(button => button.textContent === '완료 91'));
    await click(all('.job-view > button')[0]);
    await click(all('.job-line').at(-1));
    const revealed: HTMLElement[] = [];
    const original = HTMLElement.prototype.scrollIntoView;
    HTMLElement.prototype.scrollIntoView = function () { revealed.push(this); };
    vi.useFakeTimers();
    try {
      for (const view of ['map', 'time', 'map', 'time']) {
        revealed.length = 0;
        await click(id('dashboard-by-' + view));
        const map = view === 'map';
        const selector = map ? '.job-branches .job-node' : '.job-name';
        expect(all(selector)).toHaveLength(81);
        const selected = all(selector + '[aria-pressed=true]');
        expect(selected).toHaveLength(1);
        expect(selected[0]!.querySelector('strong')?.textContent).toBe(title);
        expect(selected[0]!.querySelector('.provider-mark')?.getAttribute('data-provider')).toBe('codex');
        expect(all('.job-detail h3')[0]?.textContent).toBe(title);
        expect(revealed).toEqual([map ? selected[0] : selected[0]!.closest('.job-track')]);
        if (!map) {
          const bar = all('.job-span[aria-pressed=true]')[0]!;
          expect(bar.title).toContain(title);
          expect(bar.title).toContain('1초');
          expect(bar.getAttribute('aria-label')).toBe(bar.title);
          expect(selected[0]!.querySelector('time')?.textContent).toBe('1초');
        }
        await act(async () => vi.advanceTimersByTime(5000));
        expect(revealed).toHaveLength(1);
      }
      await click(id('dashboard-by-all'));
      expect(all('.job-line')).toHaveLength(91);
      expect(all('.job-line[aria-pressed=true] strong')[0]?.textContent).toBe(title);
      await click(id('dashboard-by-time'));
      const next = all('.job-name')[1]!;
      next.focus();
      revealed.length = 0;
      await click(next);
      expect(document.activeElement).toBe(next);
      expect(revealed).toEqual([next.closest('.job-track')]);
      expect(all('.job-name')).toHaveLength(80);
      const select = all('.job-head select')[0] as HTMLSelectElement;
      select.selectedIndex = [...select.options].findIndex(option => option.text.includes('title single'));
      await act(async () => { select.dispatchEvent(new Event('change', { bubbles: true })); });
      expect(revealed).toHaveLength(2);
      expect(revealed[1]).toBe(all('.job-track')[0]);
      expect(all('.job-detail h3')[0]?.textContent).toBe('title single');
    } finally {
      vi.useRealTimers();
      if (original) HTMLElement.prototype.scrollIntoView = original;
      else Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView');
    }
  });

  it('labels each round and human wait, with no stripe for an automatic decision', async () => {
    const start = '2026-01-01T00:00:00Z', finish = '2026-01-01T01:00:00Z';
    const record = { ...loop('one', 'root'), iterations: [{ n: 2, startedAt: start, finishedAt: finish, outcome: 'failed' }],
      proposals: { items: [{ id: 'auto', auto: true, at: start, decidedAt: finish },
        { id: 'manual', title: 'Review it', at: start, decidedAt: finish, status: 'accepted' }] } } as LoopRecord;
    put({ panes: [busy('root', 300)] }, [record]);
    await page();
    await click(id('dashboard-by-time'));
    expect(all('.job-axis span')).toHaveLength(5);
    expect(all('.job-span-label').map(el => el.textContent)).toEqual(['반복 2 · 경과 시간', '승인·답변 대기']);
    expect(all('.job-span[data-wait=true]')).toHaveLength(1);
    await click(all('.job-span[data-wait=true]')[0]);
    expect(all('.job-detail')[0]?.textContent).toContain('Review it');
    await click(id('dashboard-by-map'));
    await click(id('dashboard-by-time'));
    expect(all('.job-span[aria-pressed=true]')[0]?.dataset.wait).toBe('true');
    expect(all('.job-detail')[0]?.textContent).toContain('Review it');
  });

  it('keeps offline work separate, counts paused loops once and drops a removed selection', async () => {
    await page();
    await click(id('dashboard-by-all'));
    expect(all('.job-line')).toHaveLength(11); // ten panes and one loop without a pane
    const filter = (name: string) => all('.job-head button').find(button => button.textContent === name);
    await click(filter('일시정지 1'));
    expect(all('.job-line')).toHaveLength(1);
    await click(filter('오프라인 1'));
    await click(all('.job-line')[0]);
    expect(all('.job-detail .dashboard-button')).toHaveLength(0);
    await act(async () => put({ panes: [] }, []));
    expect(all('.job-detail')).toHaveLength(0);
    expect(host.textContent).toContain(ko['dashboard.noJobs']);
  });

  const composer = { paneId: 'failed', kind: 'claude', primary: 'send', attachmentsLoading: false, attachments: [],
    placeholderKey: 'composer.placeholder.idle', queue: { items: [], held: [] } } as unknown as ComposerState;
  const edit = () => all('.job-detail button').find(b => b.textContent === ko['dashboard.edit']);
  const failedRequest = async (over: Partial<ComposerState> = {}) => {
    const source = { kind: 'desktop' };
    const text = 'Check @skill:review';
    snapshot([{ id: 'failed', status: 'idle', provider: 'codex' }]);
    store.dispatch({ kind: 'composer', state: composer });
    store.dispatch({ kind: 'pending', action: 'add', paneId: 'failed',
      request: newPendingRequest(store.getState().snapshot!.sessions[0]!, 'c', text, Date.now()) });
    store.dispatch({ kind: 'pending', action: 'answer', paneId: 'failed', clientId: 'c', outcome: 'started',
      entryId: 'user', runId: 'r', message: '', at: Date.now() });
    snapshot([{ id: 'failed', status: 'error', provider: 'codex', logs: [{ id: 'user', kind: 'user', text, source }],
      graphRuns: [{ id: 'r', status: 'error', input: text + ' generated instructions', source }] }]);
    store.dispatch({ kind: 'composer', state: { ...composer, ...over } });
    call.mockImplementation(async method => method === 'composerState' ? composer : true);
    await page();
    await click(id('dashboard-by-all'));
    await click(all('.job-head button').find(b => b.textContent === '실패 1'));
    await click(all('.job-line')[0]);
  };
  const mountEditor = async () => {
    const session = store.getState().snapshot!.sessions[0]!;
    await act(async () => {
      store.dispatch({ kind: 'shell', shell: shell({ dashboard: undefined }) });
      store.dispatch({ kind: 'choose', paneId: 'failed' });
    });
    await show(createElement('section', { className: 'pane', 'data-session-id': 'failed' }, createElement(Composer, { session })));
  };
  it('fills the actual editor once after navigation, with no send or direct draft write', async () => {
    await failedRequest();
    expect(all('.job-detail details p')[0]?.textContent).toBe('Check @skill:review');
    await click(edit());
    expect(call).toHaveBeenLastCalledWith('selectSession', { id: 'failed' });
    expect(store.getState().fills.failed).toBeUndefined();
    await mountEditor();
    expect(store.getState().fills.failed).toEqual({ text: 'Check @skill:review', seq: 1 });
    expect((id('composer-input') as HTMLTextAreaElement).value).toBe('Check @skill:review');
    expect(asked()).not.toContain('send');
    expect(asked()).not.toContain('updateDraft');
  });

  it('hides editing for attachments, loading, held deliveries and a draft known to the host', async () => {
    await failedRequest({ attachmentsLoading: true });
    expect(edit()).toBeUndefined();
    for (const over of [{ attachments: [{ id: 'file' }] }, { canSend: true }, { queue: { held: [{ id: 'held', text: 'notice', runNow: null }], items: [] } }]) {
      await act(async () => store.dispatch({ kind: 'composer', state: { ...composer, ...over } as ComposerState }));
      expect(edit()).toBeUndefined();
    }
  });

  it('rechecks host attachments before switching panes', async () => {
    await failedRequest();
    call.mockResolvedValue({ ...composer, attachmentsLoading: true });
    await click(edit());
    expect(asked()).not.toContain('selectSession');
    expect(edit()).toBeUndefined();
  });

  it('does not touch a new attachment or locally typed text during navigation', async () => {
    await failedRequest();
    const button = edit()!;
    const input = document.createElement('textarea');
    const paneHost = document.createElement('section');
    paneHost.className = 'pane';
    paneHost.dataset.sessionId = 'failed';
    input.className = 'composer-input';
    input.value = 'unsaved draft';
    paneHost.appendChild(input);
    host.appendChild(paneHost);
    await click(button);
    expect(asked()).not.toContain('selectSession');
    paneHost.remove();
    await click(button);
    call.mockResolvedValue({ ...composer, attachments: [{ id: 'next' }] });
    await mountEditor();
    expect(store.getState().fills.failed).toBeUndefined();
  });

  it('limits the initial list, exposes keyboard controls and drops the selected pane when removed', async () => {
    const many = Array.from({ length: 1000 }, (_, i) => pane('item' + i, { tone: 'done' }));
    put({ panes: many }, []);
    await page();
    await click(id('dashboard-by-all'));
    expect(all('.job-line')).toHaveLength(80);
    expect(all('.job-head button').some(b => b.textContent === '완료 1000')).toBe(true);
    const first = all('.job-line')[0]!;
    first.focus();
    expect(document.activeElement).toBe(first);
    await click(first);
    expect(first.getAttribute('aria-pressed')).toBe('true');
    expect(document.activeElement).toBe(all('.job-detail')[0]);
    await click(all('.job-line').at(-1));
    expect(document.activeElement).toBe(all('.job-detail')[0]);
    expect(all('.job-detail h3')[0]?.textContent).toBe('title item79');
    await click(first);
    await act(async () => put({ panes: many.slice(1) }, []));
    expect(all('.job-detail')).toHaveLength(0);
    await click(all('.job-view > button')[0]);
    expect(all('.job-line')).toHaveLength(160);
  });

  it('shows only a matching approval and leaves missing timestamps blank', async () => {
    put({ panes: [pane('ask', { waiting: 1, pendingRequestId: 'current' })] }, []);
    for (const key of ['old','current']) store.dispatch({ kind: 'permission', request: {
      id: key, runId: 'ask', receivedAt: '2025-01-01T00:00:00Z', state: 'pending', summary: 'summary ' + key,
      toolUseId: '', toolName: '', inputJson: '', canAllow: true, canAnswerQuestions: false, canAnswerPlan: false,
    } });
    await page();
    await click(id('dashboard-by-time'));
    expect(all('.job-span')).toHaveLength(1);
    await click(all('.job-span')[0]);
    expect(all('.job-detail')[0]!.textContent).toContain('summary current');
    await act(async () => put({ panes: [pane('ask', { waiting: 1, pendingRequestId: 'next' })] }, []));
    expect(all('.job-span')).toHaveLength(0);
    expect(host.textContent).toContain(ko['dashboard.noTime']);
  });
});
