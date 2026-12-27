// MC-311: pins every data-testid, data-* attribute, and class selector that native/tauri/src-tauri/src/perf.rs's page scripts
// query against the elements the React components actually render, so a selector rename fails vitest instead of capping CI runs at 30 s.
// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
// The one source read here: perf.rs's selectors live in page scripts inside a Rust file, so only its text names them.
import perfRsSource from '../../../../tauri/src-tauri/src/perf.rs?raw';
import { ServicesContext, type AppServices } from '../app/context';
import { Composer } from '../composer/Composer';
import type { ComposerState } from '../composer/types';
import { Conversation } from '../conversation/Conversation';
import { Dialogs } from '../dialogs/Dialogs';
import { translator } from '../i18n/locale';
import { Layout } from '../layout/Layout';
import { Block } from '../mighty/Block';
import { nodeId } from '../mighty/layout';
import { MightyView } from '../mighty/MightyView';
import { Timeline } from '../mighty/Timeline';
import type { TimelineGroup } from '../mighty/types';
import { newPendingRequest } from '../pending/requests';
import { Store } from '../store/store';
import type { AppSnapshot, RunSession } from '../store/models';
import { MenuHost } from './parts';
import { Sidebar } from './Sidebar';
import type { LayoutModel, ShellModel } from './types';

function makeSession(overrides: Partial<RunSession> = {}): RunSession {
  return {
    id: 'p-1',
    workspaceId: 'ws-1',
    kind: 'claude',
    provider: 'claude',
    model: 'claude-sonnet-5-5',
    title: 'Perf 1',
    status: 'completed',
    createdAt: '2026-12-10T00:00:00Z',
    draft: '',
    settings: { effort: 'default', permissionMode: 'default', maxTurns: null, maxBudgetUsd: null },
    logs: [
      { id: 'e-1', kind: 'user', text: 'first request', timestamp: '2026-12-10T00:00:00Z', provider: 'claude' },
    ],
    graphRuns: [
      { id: 'r-1', input: 'first request', status: 'completed', provider: 'claude', rootEntries: [], agents: [], resultEntries: [] },
    ],
    ...overrides,
  };
}

function makeServices(store: Store): AppServices {
  return {
    bridge: { call: () => Promise.resolve(null) },
    store,
    t: translator([{}]),
  } as unknown as AppServices;
}

describe('perf.rs page script selectors (MC-311)', () => {
  const prevResizeObserver = globalThis.ResizeObserver;
  beforeAll(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      globalThis.ResizeObserver = class {
        observe() {}
        unobserve() {}
        disconnect() {}
      } as unknown as typeof ResizeObserver;
    }
  });
  afterAll(() => {
    if (prevResizeObserver === undefined) {
      delete (globalThis as { ResizeObserver?: unknown }).ResizeObserver;
    } else {
      globalThis.ResizeObserver = prevResizeObserver;
    }
  });

  it('renders the sidebar workspace, its add button and the add menu\'s agent row used by addPane', async () => {
    const session = makeSession();
    const store = new Store();
    store.dispatch({
      kind: 'snapshot',
      snapshot: {
        activeWorkspaceId: 'ws-1',
        activeSessionId: 'p-1',
        workspaces: [{ id: 'ws-1', name: 'Perf project', path: '/tmp/perf' }],
        sessions: [session],
      } as unknown as AppSnapshot,
    });
    const shell = {
      workspaces: [{
        id: 'ws-1',
        name: 'Perf project',
        path: '/tmp/perf',
        local: true,
        expanded: true,
        counts: { running: 0, waiting: 0, questions: 0, permissions: 0, errors: 0, done: 1, stopped: 0, idle: 0 },
        items: [{ type: 'pane', id: 'p-1', depth: 0 }],
      }],
      panes: [{
        id: 'p-1',
        workspaceId: 'ws-1',
        kind: 'claude',
        provider: 'claude',
        title: 'Perf 1',
        tone: 'done',
        tabMark: false,
      }],
      servers: [],
      entry: { running: 0, waiting: 0, questions: 0, permissions: 0, errors: 0, done: 1, stopped: 0, idle: 0 },
      bots: [],
      status: { machine: 'local', panes: '1', running: '0' },
    } as unknown as ShellModel;
    store.dispatch({ kind: 'shell', shell });
    // The add menu's rows are the host's entries: a click on the button asks for them and draws the menu.
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    const call = vi.fn((method: string) => Promise.resolve(method === 'addMenu'
      ? { workspaceId: 'ws-1', disabled: false, entries: [{ entry: 'agent:claude', label: 'Claude Code', provider: 'claude' }] } : null));
    const host = document.body.appendChild(document.createElement('div'));
    const root = createRoot(host);
    try {
      await act(async () => root.render(createElement(ServicesContext.Provider, { value: { ...makeServices(store), bridge: { call } } as unknown as AppServices },
        createElement(MenuHost, null, createElement(Sidebar)))));
      const workspace = host.querySelector('[data-testid="sidebar-workspace"][data-workspace-id="ws-1"]');
      expect(workspace).not.toBeNull();
      await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="sidebar-add"]')!.click());
      await act(async () => host.querySelector<HTMLButtonElement>('[data-testid="add-entry-agent:claude"]')!.click());
      expect(call).toHaveBeenCalledWith('addPaneEntry', { entry: 'agent:claude', groupId: undefined, workspaceId: 'ws-1' });
    } finally {
      act(() => root.unmount());
      host.remove();
      vi.unstubAllGlobals();
    }
  });


  it('renders the resumeChoice and paneWorktreeChoice buttons used by addPane', () => {
    const store = new Store();
    store.dispatch({
      kind: 'dialog',
      id: 1,
      dialog: {
        type: 'resumeChoice',
        provider: 'claude',
        checking: false,
        title: 'Resume',
        message: 'Start new or resume?',
      },
    });
    const resumeHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: makeServices(store) }, createElement(Dialogs)),
    );
    expect(resumeHtml).toContain('data-testid="resume-choice-new"');

    const store2 = new Store();
    store2.dispatch({
      kind: 'dialog',
      id: 2,
      dialog: {
        type: 'paneWorktreeChoice',
        title: 'Worktree',
        message: 'Where should the new pane work?',
        canWorktree: false,
        worktree: 'New worktree',
        always: 'Always',
        sameFolder: 'Same folder',
        cancel: 'Cancel',
      },
    });
    const worktreeHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: makeServices(store2) }, createElement(Dialogs)),
    );
    expect(worktreeHtml).toContain('data-testid="pane-worktree-same"');
  });

  it('renders tab, tab-handle, tab-close, active pane-slot, and pane view selectors used by click_tab, addPane, and close_tab', () => {
    const session = makeSession();
    const store = new Store();
    const snapshot = {
      activeWorkspaceId: 'ws-1',
      activeSessionId: 'p-1',
      workspaces: [{ id: 'ws-1', name: 'Perf project', path: '/tmp/perf' }],
      sessions: [session],
    } as unknown as AppSnapshot;
    const shell = {
      workspaces: [],
      panes: [{
        id: 'p-1',
        workspaceId: 'ws-1',
        kind: 'claude',
        provider: 'claude',
        title: 'Perf 1',
        tone: 'done',
        tabMark: false,
      }],
      bots: [],
      status: { machine: 'local', panes: '1', running: '0' },
    } as unknown as ShellModel;
    store.dispatch({ kind: 'snapshot', snapshot });
    store.dispatch({ kind: 'shell', shell });
    const layout: LayoutModel = {
      workspaceId: 'ws-1',
      mode: 'tabs',
      root: { id: 'g-1', kind: 'group', sessionIds: ['p-1'], selectedSessionId: 'p-1', ratio: 1, children: [] },
    };
    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: makeServices(store) },
        createElement(Layout, { layout })),
    );
    expect(html).toContain('data-testid="tab"');
    expect(html).toContain('data-tab-id="p-1"');
    expect(html).toContain('class="tab-handle"');
    expect(html).toContain('class="tab-close"');
    expect(html).toContain('class="pane-slot active"');
    expect(html).toContain('data-pane-id="p-1"');
    expect(html).toContain('class="pane');
    expect(html).toContain('data-testid="mighty"');
  });

  it('renders composer-input and composer-primary mode-send selectors used by type_draft, SEND_AND_SEE, and COMPOSER_READY', () => {
    const session = makeSession();
    const store = new Store();
    const composerState = {
      paneId: 'p-1',
      kind: 'claude',
      busy: false,
      starting: false,
      stopping: false,
      canSend: true,
      checkingModels: false,
      attachmentsLoading: false,
      placeholderKey: 'composer.placeholder.idle',
      install: false,
      primary: 'send',
      primaryEnabled: true,
      worktree: false,
      worktreeEnabled: false,
      queue: { held: [], items: [] },
      attachments: [],
      attachmentsAllowed: true,
      toggles: { statusLine: null },
      worktreeAgents: [],
    } as unknown as ComposerState;
    store.dispatch({ kind: 'composer', state: composerState });
    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: makeServices(store) },
        createElement(Composer, { session })),
    );
    expect(html).toContain('data-testid="composer-input"');
    expect(html).toContain('data-testid="composer-primary"');
    expect(html).toContain('class="composer-primary mode-send"');
  });

  it('renders both optimistic [data-pending-request] and settled host request selectors in Diagram, Timeline, and Conversation', () => {
    const session = makeSession();
    const store = new Store();
    store.dispatch({
      kind: 'snapshot',
      snapshot: {
        activeWorkspaceId: 'ws-1',
        activeSessionId: 'p-1',
        workspaces: [{ id: 'ws-1', name: 'Perf project', path: '/tmp/perf' }],
        sessions: [session],
      } as unknown as AppSnapshot,
    });
    const pending = newPendingRequest(session, 'c-1', 'perf send 1', Date.now());
    store.dispatch({ kind: 'pending', action: 'add', paneId: 'p-1', request: pending });
    const services = makeServices(store);

    // Conversation: pending bubble + settled host user entry
    const convHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services },
        createElement(Conversation, { session })),
    );
    expect(convHtml).toContain('data-testid="conversation"');
    expect(convHtml).toContain('data-pending-request="c-1"');
    expect(convHtml).toContain('data-entry-id="e-1"');
    expect(convHtml).toContain('entry-user');

    // Diagram Block: settled host request block + pending request block
    const blockId = nodeId('r-1', 'request');
    const actions = {
      toggleExpand: () => {},
      startResize: () => {},
      resetSize: () => {},
      toggleFiles: () => {},
      fitResult: () => {},
      openFile: () => {},
      openInEditor: () => {},
      loadOlder: () => {},
      measured: () => {},
      foldToCard: () => {},
      openChanges: () => {},
    };
    const settledBlockHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services },
        createElement(Block, {
          paneId: 'p-1',
          provider: 'claude',
          id: blockId,
          kind: 'request',
          x: 0,
          y: 0,
          w: 360,
          h: 140,
          copy: undefined,
          extra: { input: 'perf send 1' },
          visible: true,
          selected: false,
          expanded: false,
          running: false,
          actions,
        })),
    );
    expect(settledBlockHtml).toContain('mighty-block');
    expect(settledBlockHtml).toContain('data-kind="request"');
    expect(settledBlockHtml).toContain(`data-block-id="${blockId}"`);

    const pendingBlockHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services },
        createElement(Block, {
          paneId: 'p-1',
          provider: 'claude',
          id: blockId,
          kind: 'request',
          x: 0,
          y: 0,
          w: 360,
          h: 140,
          copy: undefined,
          extra: { input: 'perf send 1', pending: { kind: 'pending', since: Date.now() } },
          visible: true,
          selected: false,
          expanded: false,
          running: false,
          actions,
        })),
    );
    expect(pendingBlockHtml).toContain(`data-pending-request="${blockId}"`);

    // MightyView container
    const mightyHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services },
        createElement(MightyView, { session })),
    );
    expect(mightyHtml).toContain('data-testid="mighty"');

    // Timeline: settled host group + pending group
    const groups: TimelineGroup[] = [{
      runId: 'r-1',
      ordinal: 1,
      title: 'Request 1',
      status: 'completed',
      statusWord: 'Done',
      tone: 'done',
      input: 'first request',
      tally: '',
      open: false,
      older: false,
      rows: [],
      resultFolds: false,
    }];
    const timelineHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services },
        createElement(Timeline, { session, groups, older: [], pending })),
    );
    expect(timelineHtml).toContain('data-testid="timeline-group"');
    expect(timelineHtml).toContain('data-run-id="r-1"');
    expect(timelineHtml).toContain('data-pending-request="pending-c-1"');
  });

  it('pins every data-testid referenced in native/tauri/src-tauri/src/perf.rs', () => {
    // Match both `[data-testid=foo]` and `[data-testid="foo"]` (including Rust-escaped `\"foo\"`).
    const found = new Set<string>();
    for (const match of perfRsSource.matchAll(/data-testid=(?:\\?"([^"\\]+)\\?"|([a-zA-Z0-9_:-]+))/g)) {
      const id = match[1] ?? match[2];
      if (id) found.add(id);
    }
    const pinned = new Set([
      'conversation',
      'mighty',
      'composer-input',
      'composer-primary',
      'tab',
      'sidebar-workspace',
      'sidebar-add',
      'add-entry-agent:claude',
      'resume-choice-new',
      'pane-worktree-same',
      'timeline-group',
    ]);
    expect([...found].sort()).toEqual([...pinned].sort());
  });
});
