// @vitest-environment jsdom
// MC-577: 봇 현황 in the window: what opens it, what it covers, and what gives the centre back.
import { act, createElement, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { OffersContext } from '../app/offers';
import { translator } from '../i18n/locale';
import { closeLoopDetail } from '../loops/events';
import type { AppSnapshot } from '../store/models';
import { Store } from '../store/store';
import type { BoardJob, BoardModel } from './botBoardRules';
import { switchSidebarTab } from './botTab';
import { closeBotBoard, openBotBoard } from './botOpen';
import { Shell } from './Shell';
import { Sidebar } from './Sidebar';
import type { ShellModel, SidebarBot } from './types';

const job = (key: string, more: Partial<BoardJob> = {}): BoardJob => ({
  key, name: key, kind: 'schedule', workspace: 'w-1', enabled: true, own: true, runnable: true, target: { kind: 'bot', handle: 'kong', pane: 'p-1' }, do: 'ask', prompt: 'Look for news.',
  runs: [], when: { at: '0 7 * * *', catchUp: 'once' }, ...more,
});
const board: BoardModel = {
  paused: false, wake: { supported: true, on: true }, listening: true, approvals: [], today: [],
  bots: [{ pane: 'p-1', handle: 'kong', asleep: false, muted: false }], jobs: [job('w-1 a b'), job('w-1 c', { target: { kind: 'bot', handle: 'gone', pane: null } })],
};
const bots = [{ id: 'p-1', handle: 'kong', asleep: false, jobs: 2, workspace: 'Project A', workspaceId: 'w-1' }] as unknown as SidebarBot[];

function fixture(shell: Partial<ShellModel> = {}): Store {
  const store = new Store();
  store.dispatch({
    kind: 'snapshot',
    snapshot: { activeWorkspaceId: 'w-1', activeSessionId: 'p-1', workspaces: [{ id: 'w-1', name: 'Project A', path: '/tmp/a' }], sessions: [], sidebarWidth: 260, layout: 'grid', theme: 'dark' } as unknown as AppSnapshot,
  });
  store.dispatch({ kind: 'shell', shell: shellOf(shell) });
  return store;
}
const shellOf = (more: Partial<ShellModel> = {}): ShellModel => ({
  version: '1.0.0', dialogOpen: false, workspaces: [], panes: [], servers: [], bots, setupNeeded: false,
  entry: { running: 0, questions: 0, permissions: 0, errors: 0, done: 0, stopped: 0, idle: 0 },
  status: { machine: 'local', panes: '1', running: '0', updateHelp: '', setup: false, chipsTitle: '', chipsTooltip: '' }, ...more,
}) as unknown as ShellModel;

let root: Root | undefined;
let host: HTMLDivElement;
const calls: [string, unknown][] = [];
const home = {
  pane: 'p-1', handle: 'kong', title: 'kong', agent: 'Claude Code', permission: 'Ask', wide: false, asleep: false, muted: false, paused: false, spent: 0, approvals: [], jobs: [],
  runs: [{ id: 'r', name: 'k', state: 'blocked', word: 'Waiting for you', reason: 'Schedule', at: '2026-12-10T00:00:00Z', times: 1, pane: 'p-1' }],
};
const answers: Record<string, unknown> = { botBoard: board, botHome: home };
const services = (store: Store): AppServices => ({
  store, t: translator([en]),
  bridge: { call: (method: string, args?: unknown) => { calls.push([method, args]); return Promise.resolve(answers[method] ?? null); } },
}) as unknown as AppServices;
const by = (id: string) => host.querySelector<HTMLElement>(`[data-testid="${id}"]`);
const settle = () => act(async () => { for (let n = 0; n < 20; n += 1) await Promise.resolve(); });
async function show(store: Store, element: ReactNode = createElement(Shell)) {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() => root!.render(createElement(ServicesContext.Provider, { value: services(store) }, element)));
  await settle();
}
/** The centre is loaded when first asked for. */
const opened = () => vi.waitFor(async () => { await settle(); expect(by('bot-board-row')).not.toBeNull(); });

beforeAll(() => { (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true; });
beforeEach(() => { calls.length = 0; });
afterEach(() => { act(() => root?.unmount()); host.remove(); });

describe('봇 현황 in the window', () => {
  it('opens from the first row of the bots tab and closes from it', async () => {
    await show(fixture());
    act(() => switchSidebarTab('bots'));
    const row = by('sidebar-bot-board')!;
    expect(by('sidebar-bots')!.firstElementChild).toBe(row);
    act(() => row.click());
    await opened();
    expect(row.getAttribute('aria-pressed')).toBe('true');
    expect(host.querySelectorAll('[data-testid="bot-board-row"]')).toHaveLength(2);
    act(() => row.click());
    expect(by('bot-board')).toBeNull();
    expect(row.getAttribute('aria-pressed')).toBe('false');
  });

  it('gives the centre back to a pane chosen, a loop or the dashboard', async () => {
    const store = fixture();
    await show(store);
    act(openBotBoard);
    await opened();
    act(closeLoopDetail);
    expect(by('bot-board')).toBeNull();
    act(openBotBoard);
    await opened();
    act(() => store.dispatch({ kind: 'shell', shell: shellOf({ dashboard: { workspaces: [] } as unknown as ShellModel['dashboard'] }) }));
    expect(by('bot-board')).toBeNull();
    act(closeBotBoard);
  });

  it.each(['bot-home-edit-by-words', 'bot-home-now-answer'])('gives it back to the pane the bot home it opened goes to (%s)', async (button) => {
    const store = fixture();
    // The pane in use already: choosing it again changes nothing the board could follow.
    const session = { id: 'p-1', workspaceId: 'w-1', kind: 'claude', provider: 'claude', title: 'kong', status: 'completed', logs: [], graphRuns: [], settings: {}, draft: '', createdAt: '2026-12-10T00:00:00Z' };
    store.dispatch({ kind: 'snapshot', snapshot: { ...store.getState().snapshot!, sessions: [session] } as unknown as AppSnapshot });
    await show(store);
    act(openBotBoard);
    await opened();
    act(() => by('bot-board-home')!.click());
    await vi.waitFor(async () => { await settle(); expect(by(button)).not.toBeNull(); });
    expect(by('bot-board')).not.toBeNull();
    act(() => by(button)!.click());
    await settle();
    expect(calls).toContainEqual(['selectSession', { id: 'p-1' }]);
    expect(by('bot-home')).toBeNull();
    expect(by('bot-board')).toBeNull();
  });

  it('covers the dashboard, whose entry then shows it again instead of hiding it', async () => {
    const store = fixture({ dashboard: { workspaces: [] } as unknown as ShellModel['dashboard'] });
    await show(store, createElement(Sidebar, { botBoard: true }));
    const entry = by('sidebar-dashboard')!;
    expect(entry.className).not.toContain('selected');
    act(() => entry.click());
    expect(calls.map(([method]) => method)).toContain('showDashboard');
    expect(calls.map(([method]) => method)).not.toContain('hideDashboard');
  });

  it('says how many approvals wait on its row', async () => {
    await show(fixture({ automationApprovals: 2 }));
    act(() => switchSidebarTab('bots'));
    expect(by('sidebar-bot-board-approvals')!.textContent).toBe('2');
  });

  it('is left out where the host cannot be asked for it', async () => {
    await show(fixture(), createElement(OffersContext.Provider, { value: { has: (method: string) => method !== 'botBoard', off: () => false } }, createElement(Sidebar)));
    act(() => switchSidebarTab('bots'));
    expect(by('sidebar-bots')).not.toBeNull();
    expect(by('sidebar-bot-board')).toBeNull();
  });

  it('asks the host by the job key, and once more before a condition is removed', async () => {
    await show(fixture());
    act(openBotBoard);
    await opened();
    const asked = (method: string) => calls.filter(([name]) => name === method).map(([, args]) => args);
    act(() => host.querySelector<HTMLElement>('[data-testid="bot-board-switch"]')!.click());
    await settle();
    expect(asked('botBoardTurn')).toEqual([{ key: 'w-1 a b', on: false }]);
    // The switch does not open or close its row.
    expect(host.querySelectorAll('[data-testid="bot-board-how"]')).toHaveLength(1);
    act(() => by('bot-board-run')!.click());
    await settle();
    expect(asked('botBoardRun')).toEqual([{ key: 'w-1 a b' }]);
    act(() => by('bot-board-remove')!.click());
    expect(asked('botBoardRemove')).toEqual([]);
    act(() => by('bot-board-remove-yes')!.click());
    await settle();
    expect(asked('botBoardRemove')).toEqual([{ key: 'w-1 c' }]);
    // Each answer is followed by a fresh read.
    expect(asked('botBoard').length).toBeGreaterThanOrEqual(4);
  });
});
