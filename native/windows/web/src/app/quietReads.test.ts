// @vitest-environment jsdom
// MC-601: what is read again on a clock leaves the page as it is; only the user's own refresh shows that it reads.
import { act, createElement, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ComparePanel } from '../compare/ComparePanel';
import { ChecksTab } from '../git/ChecksTab';
import { ChecksRefreshMs } from '../git/checksModel';
import { StatusBar } from '../shell/Chrome';
import { openReportBoxEvent, ReportBoxHost } from '../shell/ReportBox';
import type { ShellModel } from '../shell/types';
import { Store } from '../store/store';
import { ServicesContext, type AppServices } from './context';

const host = document.createElement('div');
let root: ReturnType<typeof createRoot>;
let waiting: { method: string; answer: (value: unknown) => void; refuse: () => void }[];
const services = {
  bridge: { call: (method: string) => new Promise((answer, reject) => waiting.push({ method, answer, refuse: () => reject(new Error('busy')) })) },
  store: new Store(), t: (key: string) => key,
} as unknown as AppServices;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  waiting = [];
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const draw = (node: ReactNode) => act(async () => root.render(createElement(ServicesContext.Provider, { value: services }, node)));
const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const asked = (method: string) => waiting.filter((call) => call.method === method);
const answer = (method: string, value: unknown) => act(async () => asked(method).at(-1)!.answer(value));

it('reads the checks again without a spinner, and with one when the user refreshes', async () => {
  const part = { ok: false, reason: 'failed' };
  const model = { git: part, pr: part, checks: part, threads: part, checklist: part, warnings: [] };
  const tab = (refreshNonce: number) => createElement(ChecksTab, {
    workspaceId: 'w', paneId: null, active: true, refreshNonce, busy: false, onFixChecks: () => {}, onToComposer: () => {},
  });
  const spinner = () => host.querySelector('.dialog-spinner');
  await draw(tab(0));
  expect(spinner()).not.toBeNull();
  await answer('gitWorkbenchChecks', model);
  const before = host.innerHTML;
  await pass(ChecksRefreshMs);
  expect(asked('gitWorkbenchChecks')).toHaveLength(2);
  expect(host.innerHTML).toBe(before);
  // Pressed while the clock's read is under way.
  await draw(tab(1));
  expect(asked('gitWorkbenchChecks')).toHaveLength(3);
  expect(spinner()).not.toBeNull();
  await answer('gitWorkbenchChecks', model);
  expect(host.innerHTML).toBe(before);
});

it('reads the compared runs again without switching the button off, and off when the user presses it', async () => {
  await draw(createElement(ComparePanel, { paneId: 'p', compareId: 'c', onClose: () => {} }));
  const button = () => document.querySelector<HTMLButtonElement>('[aria-label="compare.view.refresh"]')!;
  const view = { id: 'c', children: [] };
  await answer('compareView', view);
  expect(button().disabled).toBe(false);
  await pass(10_000);
  expect(asked('compareView')).toHaveLength(2);
  expect(button().disabled).toBe(false);
  await act(async () => button().click());
  expect(asked('compareView')).toHaveLength(3);
  expect(button().disabled).toBe(true);
  // The clock's earlier read ends first: the user's is still under way.
  await act(async () => asked('compareView')[1]!.answer(view));
  expect(button().disabled).toBe(true);
  await answer('compareView', view);
  expect(button().disabled).toBe(false);
});

it('keeps the reports listed when a read of the clock fails', async () => {
  await draw(createElement(ReportBoxHost));
  await act(async () => { window.dispatchEvent(new CustomEvent(openReportBoxEvent, { detail: { tab: 'bots' } })); });
  const report = { id: 'r1', handle: 'bot', status: 'failed', summary: 'the kept report', items: [], at: '2026-12-20T00:00:00Z', record: 'rec', read: true, repeat: 1 };
  await answer('botReports', { reports: [report], digestTime: '09:00' });
  expect(document.body.textContent).toContain('the kept report');
  await pass(60_000);
  expect(asked('botReports')).toHaveLength(2);
  await act(async () => asked('botReports').at(-1)!.refuse());
  expect(document.body.textContent).toContain('the kept report');
});

it('switches the usage refresh off only while the host says the user asked', async () => {
  const bar = (refreshing: boolean) => createElement(StatusBar, {
    shell: {
      status: { machine: 'local', panes: '1', running: '0', chips: [{ provider: 'codex', name: 'Codex', words: [{ text: '20%', warning: false }] }] },
      usage: { title: 'Usage', refreshLabel: 'Refresh', refreshTooltip: 'Refresh', refreshing, shared: '', cards: [] },
    } as unknown as ShellModel,
    usageOpen: false, setUsageOpen: () => {},
  });
  const button = () => host.querySelector<HTMLButtonElement>('[data-testid="status-usage-refresh"]')!;
  await draw(bar(false));
  expect(button().disabled).toBe(false);
  expect(button().querySelector('svg')).not.toBeNull();
  await draw(bar(true));
  await pass(1000);
  expect(button().disabled).toBe(true);
  expect(button().querySelector('[data-pending="loading"]')).not.toBeNull();
});
