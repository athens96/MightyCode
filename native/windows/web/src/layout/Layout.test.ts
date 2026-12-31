// MC-579: a split that comes or goes beside a tab group (a terminal an agent, a bot or a loop opened) leaves the group's own elements
// in the page, so the keyboard stays in the pane the person types in.
// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import type { LayoutModel, ShellModel } from '../shell/types';
import type { AppSnapshot, PaneLayoutNode } from '../store/models';
import { Store } from '../store/store';
import { Layout } from './Layout';

const tabs = (id: string, sessionIds: string[], selected = sessionIds[0]): PaneLayoutNode =>
  ({ id, kind: 'tabs', sessionIds, selectedSessionId: selected, axis: 'horizontal', ratio: 0.5, children: [] }) as unknown as PaneLayoutNode;
const split = (id: string, a: PaneLayoutNode, b: PaneLayoutNode, axis = 'horizontal'): PaneLayoutNode =>
  ({ id, kind: 'split', sessionIds: [], axis, ratio: 0.5, children: [a, b] }) as unknown as PaneLayoutNode;

const panes = ['p-1', 'p-2', 't-1'];
let host: HTMLElement;
let root: Root;
let store: Store;

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  store = new Store();
  store.dispatch({
    kind: 'snapshot',
    snapshot: {
      activeWorkspaceId: 'ws-1', activeSessionId: 'p-1', workspaces: [{ id: 'ws-1', name: 'w', path: '/tmp/w' }],
      sessions: panes.map((id) => ({
        id, workspaceId: 'ws-1', kind: 'claude', provider: 'claude', model: 'm', title: id, status: 'completed', createdAt: '2026-12-10T00:00:00Z', draft: '',
        settings: { effort: 'default', permissionMode: 'default', maxTurns: null, maxBudgetUsd: null }, logs: [], graphRuns: [],
      })),
    } as unknown as AppSnapshot,
  });
  store.dispatch({
    kind: 'shell',
    shell: { workspaces: [], panes: panes.map((id) => ({ id, workspaceId: 'ws-1', kind: 'claude', provider: 'claude', title: id, tone: 'idle', tabMark: false })), bots: [] } as unknown as ShellModel,
  });
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.unstubAllGlobals();
});

const services = () => ({ bridge: { call: () => Promise.resolve(null) }, store, t: translator([{}]) }) as unknown as AppServices;
const show = (node: PaneLayoutNode) => act(() => root.render(createElement(ServicesContext.Provider, { value: services() },
  createElement(Layout, { layout: { workspaceId: 'ws-1', mode: 'custom', root: node } as unknown as LayoutModel }))));
const group = (id: string) => host.querySelector<HTMLElement>(`[data-testid="tab-group"][data-group-id="${id}"]`);
const shownGroups = () => [...host.querySelectorAll<HTMLElement>('[data-testid="tab-group"]')].map((g) => g.dataset.groupId);

it('keeps the keyboard in a pane when a split comes beside it and goes again', () => {
  show(tabs('g-1', ['p-1']));
  const pane = group('g-1')!.querySelector<HTMLElement>('[data-pane-id="p-1"]')!;
  const field = pane.querySelector<HTMLElement>('button, textarea, [tabindex]')!;
  field.focus();
  expect(document.activeElement).toBe(field);
  const still = () => {
    expect(group('g-1')!.querySelector('[data-pane-id="p-1"]')).toBe(pane);
    expect(document.activeElement).toBe(field);
  };

  show(split('s-1', tabs('g-1', ['p-1']), tabs('g-2', ['t-1'])));
  expect(shownGroups()).toEqual(['g-1', 'g-2']);
  still();
  // One more level around it, and the groups' order turned round.
  show(split('s-2', tabs('g-3', ['p-2']), split('s-1', tabs('g-2', ['t-1']), tabs('g-1', ['p-1'])), 'vertical'));
  expect(shownGroups().sort()).toEqual(['g-1', 'g-2', 'g-3']);
  still();
  show(split('s-2', tabs('g-3', ['p-2']), tabs('g-1', ['p-1'])));
  still();
  show(tabs('g-1', ['p-1']));
  expect(shownGroups()).toEqual(['g-1']);
  still();
});

it('lays each group over its place in the splits', () => {
  const boxes: Record<string, [number, number, number, number]> = { 'g-1': [12, 8, 300, 500], 'g-2': [320, 8, 200, 500] };
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const [left, top, width, height] = this.className === 'dock-content' ? [10, 8, 510, 500] : boxes[this.dataset.placeId ?? ''] ?? [0, 0, 0, 0];
    return new DOMRect(left, top, width, height);
  });
  show(split('s-1', tabs('g-1', ['p-1']), tabs('g-2', ['t-1'])));
  const at = (id: string) => { const { left, top, width, height } = group(id)!.style; return [left, top, width, height]; };
  expect(at('g-1')).toEqual(['2px', '0px', '300px', '500px']);
  expect(at('g-2')).toEqual(['310px', '0px', '200px', '500px']);
  vi.restoreAllMocks();
});
