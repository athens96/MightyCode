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
import type { DashboardModel, PaneInfo, ShellModel } from '../shell/types';
import type { AppSnapshot } from '../store/models';
import { Store } from '../store/store';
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
  vi.unstubAllGlobals();
});

describe('작업 현황 by state', () => {
  const page = () => show(createElement(Dashboard, { model, onUsage() {} }));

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
  });
});
