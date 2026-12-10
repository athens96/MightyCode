import { describe, expect, it, vi } from 'vitest';
import type { PaneInfo, ShellModel, SidebarWorkspace } from '../shell/types';
import { reconcileById, reconcileShell, reconcileValue } from './reconcile';
import { Store } from './store';

function makePane(id: string, meta = 'idle'): PaneInfo {
  return {
    id,
    workspaceId: 'ws-1',
    title: `Pane ${id}`,
    help: `Pane ${id}`,
    kind: 'claude',
    provider: 'claude',
    beta: false,
    tone: 'done',
    word: 'Done',
    settled: true,
    meta,
    tabMark: false,
    waiting: 0,
    dashMeta: '',
    activityError: false,
  };
}

function makeWorkspace(id: string, paneIds: string[]): SidebarWorkspace {
  return {
    id,
    name: `WS ${id}`,
    path: `/tmp/${id}`,
    local: true,
    expanded: true,
    counts: { running: 0, questions: 0, permissions: 0, errors: 0, done: paneIds.length, stopped: 0, idle: 0 },
    items: paneIds.map((paneId) => ({ type: 'pane' as const, id: paneId, depth: 0 })),
  };
}

function makeShell(pane2Meta = 'idle'): ShellModel {
  return {
    version: '0.1.0',
    dialogOpen: false,
    panes: [makePane('p-1'), makePane('p-2', pane2Meta), makePane('p-3')],
    workspaces: [makeWorkspace('ws-1', ['p-1', 'p-2']), makeWorkspace('ws-2', ['p-3'])],
    entry: { running: 0, questions: 0, permissions: 0, errors: 0, done: 3, stopped: 0, idle: 0 },
    bots: [],
    servers: [],
    header: { id: 'ws-1', name: 'WS ws-1', path: '/tmp/ws-1', filesEnabled: true, filesHelp: '', workMapEnabled: true, workMapHelp: '' },
    layout: {
      workspaceId: 'ws-1',
      mode: 'tabs',
      root: { id: 'g-1', kind: 'tabs', sessionIds: ['p-1', 'p-2'], selectedSessionId: 'p-1', ratio: 1, children: [] },
    },
    status: { machine: 'local', panes: '3', running: '0', updateHelp: '', setup: false, chipsTitle: '', chipsTooltip: '' },
    setupNeeded: false,
  };
}

describe('store structural sharing (MC-302)', () => {
  it('reconcileValue preserves object and array identity when structurally identical', () => {
    const prev = { a: 1, nested: { x: 'hi', list: [1, { k: true }] } };
    const next = { a: 1, nested: { x: 'hi', list: [1, { k: true }] } };
    expect(reconcileValue(prev, next)).toBe(prev);

    const changed = { a: 2, nested: { x: 'hi', list: [1, { k: true }] } };
    const merged = reconcileValue(prev, changed);
    expect(merged).not.toBe(prev);
    expect(merged.nested).toBe(prev.nested);
  });

  it('reconcileById keeps references for unchanged records even when order or siblings change', () => {
    const a = { id: 'a', v: 1 };
    const b = { id: 'b', v: 2 };
    const c = { id: 'c', v: 3 };
    const prev = [a, b, c];
    const next = [{ id: 'c', v: 3 }, { id: 'a', v: 1 }, { id: 'b', v: 99 }];
    const merged = reconcileById(prev, next);
    expect(merged).not.toBe(prev);
    expect(merged[0]).toBe(c);
    expect(merged[1]).toBe(a);
    expect(merged[2]).not.toBe(b);
    expect(merged[2]!.v).toBe(99);
  });

  it('reconcileShell returns prev on identical shell push and preserves unrelated panes/workspaces/layout on partial change', () => {
    const s1 = makeShell('idle');
    const s1Clone = makeShell('idle');
    expect(reconcileShell(s1, s1Clone)).toBe(s1);

    const s2 = makeShell('running tool');
    const merged = reconcileShell(s1, s2);
    expect(merged).not.toBe(s1);
    expect(merged.panes[0]).toBe(s1.panes[0]);
    expect(merged.panes[1]).not.toBe(s1.panes[1]);
    expect(merged.panes[2]).toBe(s1.panes[2]);
    expect(merged.workspaces).toBe(s1.workspaces);
    expect(merged.layout).toBe(s1.layout);
    expect(merged.header).toBe(s1.header);
    expect(merged.status).toBe(s1.status);
    expect(merged.entry).toBe(s1.entry);
  });

  it('Store skips subscriber notifications when a shell or cards push is structurally identical', () => {
    const store = new Store();
    store.dispatch({ kind: 'shell', shell: makeShell('idle') });
    store.dispatch({ kind: 'cards', paneId: 'p-1', cards: [{ kind: 'nextActions', entryId: 'e1', actions: ['Go'] }] });

    const listener = vi.fn();
    store.subscribe(listener);

    store.dispatch({ kind: 'shell', shell: makeShell('idle') });
    store.dispatch({ kind: 'cards', paneId: 'p-1', cards: [{ kind: 'nextActions', entryId: 'e1', actions: ['Go'] }] });
    expect(listener).not.toHaveBeenCalled();

    store.dispatch({ kind: 'shell', shell: makeShell('busy') });
    expect(listener).toHaveBeenCalledTimes(1);
  });

  it('reconcileValue defines own __proto__ keys safely without mutating the object prototype', () => {
    const prev = JSON.parse('{"a":1}') as Record<string, unknown>;
    const next = JSON.parse('{"a":2,"__proto__":{"polluted":true}}') as Record<string, unknown>;
    const merged = reconcileValue(prev, next);
    expect(Object.getPrototypeOf(merged)).toBe(Object.prototype);
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
    expect(Object.prototype.hasOwnProperty.call(merged, '__proto__')).toBe(true);
  });
});
