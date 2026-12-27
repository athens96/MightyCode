// @vitest-environment jsdom
// MC-302: render-count regression tests using real Store + React.Profiler in jsdom.
import { act, createElement, memo, Profiler, type ProfilerOnRenderCallback } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { ServicesContext, useStoreSelector, type AppServices } from './context';
import { Cards } from '../cards/Cards';
import { Composer } from '../composer/Composer';
import { isReadingAloud, setTestSpeechSynthesisDriver } from '../composer/readAloud';
import type { ComposerState } from '../composer/types';
import { Conversation } from '../conversation/Conversation';
import { ShellBlock } from '../conversation/ShellBlock';
import { translator } from '../i18n/locale';
import { Layout } from '../layout/Layout';
import { closeLoopDetail, openLoopDetail } from '../loops/events';
import type { LoopRecord } from '../loops/types';
import { useNow } from '../loops/useNow';
import { PaneShownContext } from '../pane/shown';
import { PaneView } from '../pane/PaneView';
import { WorktreeBar } from '../pane/WorktreeBar';
import { entries as terminalEntries, type TerminalEntry } from '../panes/terminal/entries';
import { TerminalView } from '../panes/terminal/TerminalView';
import { Banners, StatusBar, WorkspaceHeader } from '../shell/Chrome';
import { Shell } from '../shell/Shell';
import { Sidebar, sidebarSearchId } from '../shell/Sidebar';
import type { LayoutModel, PaneInfo, ShellModel, SidebarWorkspace } from '../shell/types';
import type { AppSnapshot, LogEntry, RunSession } from '../store/models';
import { Store } from '../store/store';

function makeEntry(id: string, kind: LogEntry['kind'], text: string): LogEntry {
  return { id, kind, text, timestamp: '2026-12-10T00:00:00Z', provider: 'claude' };
}

function makeSession(id: string, workspaceId: string, overrides: Partial<RunSession> = {}): RunSession {
  return {
    id,
    workspaceId,
    kind: 'claude',
    provider: 'claude',
    model: 'claude-sonnet-5-5',
    title: `Pane ${id}`,
    status: 'completed',
    createdAt: '2026-12-10T00:00:00Z',
    draft: '',
    settings: { effort: 'default', permissionMode: 'default', maxTurns: null, maxBudgetUsd: null },
    logs: [
      makeEntry(`${id}-e1`, 'user', 'first prompt'),
      makeEntry(`${id}-e2`, 'assistant', 'first reply'),
      makeEntry(`${id}-e3`, 'user', 'second prompt'),
      makeEntry(`${id}-e4`, 'assistant', 'second reply'),
    ],
    graphRuns: [],
    ...overrides,
  };
}

function makeComposerState(paneId: string, overrides: Partial<ComposerState> = {}): ComposerState {
  return {
    paneId,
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
    header: { word: 'Done', tone: 'done', timed: false, rest: '', help: '' },
    ...overrides,
  } as unknown as ComposerState;
}

function makePaneInfo(id: string, workspaceId: string, overrides: Partial<PaneInfo> = {}): PaneInfo {
  return {
    id,
    workspaceId,
    title: `Pane ${id}`,
    help: `Pane ${id}`,
    kind: 'claude',
    provider: 'claude',
    beta: false,
    tone: 'done',
    word: 'Done',
    settled: true,
    agent: 'claude',
    agentLabel: 'Claude',
    meta: 'idle',
    tabMark: false,
    waiting: 0,
    dashMeta: '',
    activityError: false,
    ...overrides,
  };
}

function makeLayout(selectedInLeft = 'p-1'): LayoutModel {
  return {
    workspaceId: 'ws-1',
    mode: 'columns',
    root: {
      id: 'split-1',
      kind: 'split',
      axis: 'horizontal',
      ratio: 0.5,
      sessionIds: [],
      children: [
        { id: 'g-1', kind: 'tabs', sessionIds: ['p-1', 'p-3'], selectedSessionId: selectedInLeft, ratio: 1, children: [] },
        { id: 'g-2', kind: 'tabs', sessionIds: ['p-2'], selectedSessionId: 'p-2', ratio: 1, children: [] },
      ],
    },
  };
}

function makeShell(overrides: { pane2Meta?: string; pane2Tone?: PaneInfo['tone']; selectedInLeft?: string } = {}): ShellModel {
  const ws1: SidebarWorkspace = {
    id: 'ws-1',
    name: 'Project A',
    path: '/tmp/project-a',
    local: true,
    expanded: true,
    counts: { running: 0, questions: 0, permissions: 0, errors: 0, done: 3, stopped: 0, idle: 0 },
    items: [
      { type: 'pane', id: 'p-1', depth: 0 },
      { type: 'pane', id: 'p-2', depth: 0 },
      { type: 'pane', id: 'p-3', depth: 0 },
    ],
  };
  const ws2: SidebarWorkspace = {
    id: 'ws-2',
    name: 'Project B',
    path: '/tmp/project-b',
    local: true,
    expanded: true,
    counts: { running: 0, questions: 0, permissions: 0, errors: 0, done: 1, stopped: 0, idle: 0 },
    items: [{ type: 'pane', id: 'p-4', depth: 0 }],
  };
  return {
    version: '0.1.0',
    dialogOpen: false,
    workspaces: [ws1, ws2],
    panes: [
      makePaneInfo('p-1', 'ws-1'),
      makePaneInfo('p-2', 'ws-1', { meta: overrides.pane2Meta ?? 'idle', tone: overrides.pane2Tone ?? 'done' }),
      makePaneInfo('p-3', 'ws-1'),
      makePaneInfo('p-4', 'ws-2'),
    ],
    servers: [],
    entry: { running: 0, questions: 0, permissions: 0, errors: 0, done: 4, stopped: 0, idle: 0 },
    bots: [],
    header: {
      id: 'ws-1',
      name: 'Project A',
      path: '/tmp/project-a',
      filesEnabled: true,
      filesHelp: '',
      workMapEnabled: true,
      workMapHelp: '',
    },
    layout: makeLayout(overrides.selectedInLeft ?? 'p-1'),
    status: { machine: 'local', panes: '4', running: '0', updateHelp: '', setup: false, chipsTitle: '', chipsTooltip: '' },
    setupNeeded: false,
  };
}

function makeFixtureStore(): Store {
  const store = new Store();
  const s1 = makeSession('p-1', 'ws-1');
  const s2 = makeSession('p-2', 'ws-1');
  const s3 = makeSession('p-3', 'ws-1');
  const s4 = makeSession('p-4', 'ws-2');
  store.dispatch({
    kind: 'snapshot',
    snapshot: {
      activeWorkspaceId: 'ws-1',
      activeSessionId: 'p-1',
      workspaces: [
        { id: 'ws-1', name: 'Project A', path: '/tmp/project-a' },
        { id: 'ws-2', name: 'Project B', path: '/tmp/project-b' },
      ],
      sessions: [s1, s2, s3, s4],
      sidebarCollapsed: false,
      sidebarWidth: 260,
      layout: 'columns',
      theme: 'dark',
    } as unknown as AppSnapshot,
  });
  store.dispatch({ kind: 'shell', shell: makeShell() });
  store.dispatch({ kind: 'composer', state: makeComposerState('p-1') });
  store.dispatch({ kind: 'composer', state: makeComposerState('p-2') });
  store.dispatch({ kind: 'composer', state: makeComposerState('p-3') });
  store.dispatch({ kind: 'cards', paneId: 'p-1', cards: [] });
  store.dispatch({ kind: 'cards', paneId: 'p-2', cards: [] });
  store.dispatch({ kind: 'cards', paneId: 'p-3', cards: [] });
  return store;
}

function makeServices(store: Store, callSpy?: (method: string, args?: unknown) => void): AppServices {
  return {
    bridge: {
      call: (method: string, args?: unknown) => {
        callSpy?.(method, args);
        return Promise.resolve(null);
      },
    },
    store,
    t: translator([{}]),
  } as unknown as AppServices;
}

class RenderCounter {
  readonly counts = new Map<string, number>();

  onRender: ProfilerOnRenderCallback = (id, phase) => {
    if (phase === 'update' || phase === 'nested-update') {
      this.counts.set(id, (this.counts.get(id) ?? 0) + 1);
    }
  };

  reset() {
    this.counts.clear();
  }

  get(id: string): number {
    return this.counts.get(id) ?? 0;
  }
}

describe('MC-302 render-count profiling & regressions', () => {
  const roots: Array<{ root: Root; host: HTMLElement }> = [];
  const prevActEnv = (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT;
  const prevResizeObserver = globalThis.ResizeObserver;
  const prevMatchMedia = window.matchMedia;
  const prevScrollIntoView = Element.prototype.scrollIntoView;

  beforeAll(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    globalThis.ResizeObserver = class {
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver;
    window.matchMedia = (() => ({
      matches: false,
      media: '',
      onchange: null,
      addListener() {},
      removeListener() {},
      addEventListener() {},
      removeEventListener() {},
      dispatchEvent: () => false,
    })) as unknown as typeof window.matchMedia;
    Element.prototype.scrollIntoView = () => {};
  });

  afterEach(() => {
    for (const item of roots.splice(0)) {
      act(() => item.root.unmount());
      item.host.remove();
    }
    vi.useRealTimers();
  });

  afterAll(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = prevActEnv;
    globalThis.ResizeObserver = prevResizeObserver;
    window.matchMedia = prevMatchMedia;
    Element.prototype.scrollIntoView = prevScrollIntoView;
  });

  function mount(node: ReturnType<typeof createElement>): HTMLElement {
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    act(() => {
      root.render(node);
    });
    roots.push({ root, host });
    return host;
  }

  it('skips Pane A, Sidebar chrome, and no-op Shell/Layout updates on unrelated pushes to Pane B', () => {
    const store = makeFixtureStore();
    const services = makeServices(store);
    const counter = new RenderCounter();
    const s1 = store.getState().snapshot!.sessions.find((s) => s.id === 'p-1')!;
    const setUsageOpen = () => {};

    mount(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(Profiler, { id: 'Shell', onRender: counter.onRender }, createElement(Shell)),
        createElement(Profiler, { id: 'Sidebar', onRender: counter.onRender }, createElement(Sidebar)),
        createElement(Profiler, { id: 'Banners', onRender: counter.onRender }, createElement(Banners)),
        createElement(Profiler, { id: 'StatusBar', onRender: counter.onRender }, createElement(StatusBar, { usageOpen: false, setUsageOpen })),
        createElement(Profiler, { id: 'Layout', onRender: counter.onRender }, createElement(Layout, { layout: store.getState().shell!.layout! })),
        createElement(Profiler, { id: 'PaneA', onRender: counter.onRender }, createElement(PaneView, { session: s1 })),
        createElement(Profiler, { id: 'PaneA.Conversation', onRender: counter.onRender }, createElement(Conversation, { session: s1 })),
        createElement(Profiler, { id: 'PaneA.Composer', onRender: counter.onRender }, createElement(Composer, { session: s1 })),
        createElement(Profiler, { id: 'PaneA.Cards', onRender: counter.onRender }, createElement(Cards, { paneId: 'p-1' })),
      ),
    );

    // 1. Fresh shell push where ONLY pane B (p-2) changed meta/tone
    counter.reset();
    act(() => {
      store.dispatch({ kind: 'shell', shell: makeShell({ pane2Meta: 'thinking...', pane2Tone: 'run' }) });
    });
    expect(counter.get('PaneA')).toBe(0);
    expect(counter.get('PaneA.Conversation')).toBe(0);
    expect(counter.get('PaneA.Composer')).toBe(0);
    expect(counter.get('PaneA.Cards')).toBe(0);
    expect(counter.get('Banners')).toBe(0);
    expect(counter.get('StatusBar')).toBe(0);

    // 2. Identical shell push (fresh JSON from host, nothing changed)
    counter.reset();
    act(() => {
      store.dispatch({ kind: 'shell', shell: makeShell({ pane2Meta: 'thinking...', pane2Tone: 'run' }) });
    });
    expect(counter.get('Shell')).toBe(0);
    expect(counter.get('Sidebar')).toBe(0);
    expect(counter.get('Layout')).toBe(0);
    expect(counter.get('PaneA')).toBe(0);

    // 3. Delta push to pane B (p-2) appending a log entry
    counter.reset();
    act(() => {
      store.dispatch({
        kind: 'delta',
        sessions: [{ id: 'p-2', logs: { added: [makeEntry('p-2-e5', 'assistant', 'streaming...')] } }],
        removed: [],
      });
    });
    expect(counter.get('Sidebar')).toBe(0);
    expect(counter.get('PaneA')).toBe(0);
    expect(counter.get('PaneA.Conversation')).toBe(0);
    expect(counter.get('PaneA.Composer')).toBe(0);
    expect(counter.get('PaneA.Cards')).toBe(0);

    // 4. Activity push to pane B (p-2)
    counter.reset();
    act(() => {
      store.dispatch({
        kind: 'event',
        event: {
          sessionId: 'p-2',
          type: 'activity',
          activity: { id: 'a-1', provider: 'claude', kind: 'tool', state: 'running', toolName: 'Bash', summary: 'ls' },
        },
      });
    });
    expect(counter.get('Sidebar')).toBe(0);
    expect(counter.get('PaneA')).toBe(0);
    expect(counter.get('PaneA.Conversation')).toBe(0);
    expect(counter.get('PaneA.Composer')).toBe(0);
    expect(counter.get('PaneA.Cards')).toBe(0);

    // 5. Composer push to pane B (p-2)
    counter.reset();
    act(() => {
      store.dispatch({ kind: 'composer', state: makeComposerState('p-2', { busy: true }) });
    });
    expect(counter.get('Sidebar')).toBe(0);
    expect(counter.get('PaneA')).toBe(0);
    expect(counter.get('PaneA.Composer')).toBe(0);

    // 6. Cards push to pane B (p-2)
    counter.reset();
    act(() => {
      store.dispatch({ kind: 'cards', paneId: 'p-2', cards: [{ kind: 'nextActions', entryId: 'e1', actions: ['Run tests'] }] });
    });
    expect(counter.get('Sidebar')).toBe(0);
    expect(counter.get('PaneA')).toBe(0);
    expect(counter.get('PaneA.Cards')).toBe(0);
  });

  it('memoizes Composer and Cards across same-pane streaming log deltas', () => {
    const store = makeFixtureStore();
    const services = makeServices(store);
    const composerCompare = (Composer as unknown as { compare: (a: { session: RunSession }, b: { session: RunSession }) => boolean }).compare;
    const before = store.getState().snapshot!.sessions.find((s) => s.id === 'p-1')!;

    // Verify Composer's memo comparator treats log-only deltas as equal.
    const afterDelta: RunSession = {
      ...before,
      logs: [...before.logs, makeEntry('p-1-e5', 'assistant', 'chunk 1')],
    };
    expect(composerCompare({ session: before }, { session: afterDelta })).toBe(true);

    // Verify mounted subtree with memoized wrappers around Composer & Cards does not re-render them when Pane A streams.
    let composerRenders = 0;
    let cardsRenders = 0;
    let conversationRenders = 0;

    const TrackedComposer = memo(
      function TrackedComposer({ session }: { session: RunSession }) {
        composerRenders += 1;
        return createElement(Composer, { session });
      },
      composerCompare,
    );
    const TrackedCards = memo(function TrackedCards({ paneId }: { paneId: string }) {
      cardsRenders += 1;
      return createElement(Cards, { paneId });
    });
    const TrackedConversation = memo(function TrackedConversation({ session }: { session: RunSession }) {
      conversationRenders += 1;
      return createElement(Conversation, { session });
    });

    function PaneHarness() {
      const s1 = useStoreSelector((state) => state.snapshot!.sessions.find((s) => s.id === 'p-1')!);
      return createElement(
        'div',
        null,
        createElement(TrackedConversation, { session: s1 }),
        createElement(TrackedCards, { paneId: s1.id }),
        createElement(TrackedComposer, { session: s1 }),
      );
    }

    const host = mount(createElement(ServicesContext.Provider, { value: services }, createElement(PaneHarness)));
    const settledRow = host.querySelector('[data-entry-id="p-1-e1"]');

    composerRenders = 0;
    cardsRenders = 0;
    conversationRenders = 0;

    act(() => {
      store.dispatch({
        kind: 'delta',
        sessions: [{ id: 'p-1', logs: { added: [makeEntry('p-1-e5', 'assistant', 'chunk 1')] } }],
        removed: [],
      });
    });

    expect(conversationRenders).toBe(1);
    expect(composerRenders).toBe(0);
    expect(cardsRenders).toBe(0);
    // Existing settled entry DOM node is preserved intact.
    expect(host.querySelector('[data-entry-id="p-1-e1"]')).toBe(settledRow);
  });

  it('skips unrelated ShellBlock re-renders on other-pane deltas and same-pane streaming shellRun output', () => {
    const store = makeFixtureStore();
    const services = makeServices(store);
    const counter = new RenderCounter();

    mount(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(
          Profiler,
          { id: 'ShellBlock1', onRender: counter.onRender },
          createElement(ShellBlock, { text: 'echo 1', language: 'bash', paneId: 'p-1', runKey: 'k1', command: 'echo 1' }),
        ),
        createElement(
          Profiler,
          { id: 'ShellBlock2', onRender: counter.onRender },
          createElement(ShellBlock, { text: 'echo 2', language: 'bash', paneId: 'p-1', runKey: 'k2', command: 'echo 2' }),
        ),
      ),
    );

    // Other pane delta
    counter.reset();
    act(() => {
      store.dispatch({
        kind: 'delta',
        sessions: [{ id: 'p-2', logs: { added: [makeEntry('p-2-e5', 'assistant', 'other')] } }],
        removed: [],
      });
    });
    expect(counter.get('ShellBlock1')).toBe(0);
    expect(counter.get('ShellBlock2')).toBe(0);

    // Start block 2 (busy transitions false -> true on block 1)
    act(() => {
      const s1 = store.getState().snapshot!.sessions.find((s) => s.id === 'p-1')!;
      store.dispatch({
        kind: 'delta',
        sessions: [{
          id: 'p-1',
          session: {
            ...s1,
            shellRuns: [{ key: 'k2', command: 'echo 2', state: 'running', output: 'line 1\n', startedAt: '2026-12-10T00:00:00Z' }],
          },
        }],
        removed: [],
      });
    });

    // Stream additional output lines to block 2 while already running: block 1 must NOT re-render.
    counter.reset();
    act(() => {
      const s1 = store.getState().snapshot!.sessions.find((s) => s.id === 'p-1')!;
      store.dispatch({
        kind: 'delta',
        sessions: [{
          id: 'p-1',
          session: {
            ...s1,
            shellRuns: [{ key: 'k2', command: 'echo 2', state: 'running', output: 'line 1\nline 2\nline 3\n', startedAt: '2026-12-10T00:00:00Z' }],
          },
        }],
        removed: [],
      });
    });
    expect(counter.get('ShellBlock1')).toBe(0);
    expect(counter.get('ShellBlock2')).toBe(1);
  });

  it('pauses hidden background tab subscriptions while preserving draft and catches up on reveal', () => {
    const store = makeFixtureStore();
    const services = makeServices(store);
    const counter = new RenderCounter();

    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    roots.push({ root, host });

    const renderWithShown = (shown: boolean) => {
      const s3 = store.getState().snapshot!.sessions.find((s) => s.id === 'p-3')!;
      return createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(
          PaneShownContext.Provider,
          { value: shown },
          createElement(Profiler, { id: 'HiddenPane.PaneView', onRender: counter.onRender }, createElement(PaneView, { session: s3 })),
          createElement(Profiler, { id: 'HiddenPane.Conversation', onRender: counter.onRender }, createElement(Conversation, { session: s3 })),
          createElement(Profiler, { id: 'HiddenPane.Composer', onRender: counter.onRender }, createElement(Composer, { session: s3 })),
          createElement(Profiler, { id: 'HiddenPane.Cards', onRender: counter.onRender }, createElement(Cards, { paneId: 'p-3' })),
        ),
      );
    };

    // Mount hidden background tab
    act(() => root.render(renderWithShown(false)));

    counter.reset();
    act(() => {
      store.dispatch({
        kind: 'event',
        event: {
          sessionId: 'p-3',
          type: 'activity',
          activity: { id: 'a-h', provider: 'claude', kind: 'tool', state: 'running', toolName: 'Read', summary: 'x.ts' },
        },
      });
      store.dispatch({ kind: 'composer', state: makeComposerState('p-3', { busy: true, primary: 'stop' }) });
      store.dispatch({ kind: 'cards', paneId: 'p-3', cards: [{ kind: 'nextActions', entryId: 'e1', actions: ['Next'] }] });
    });

    // Zero renders while hidden!
    expect(counter.get('HiddenPane.PaneView')).toBe(0);
    expect(counter.get('HiddenPane.Conversation')).toBe(0);
    expect(counter.get('HiddenPane.Composer')).toBe(0);
    expect(counter.get('HiddenPane.Cards')).toBe(0);

    // Reveal the tab: immediately catches up to the latest cards & composer state.
    act(() => root.render(renderWithShown(true)));
    expect(host.querySelector('[data-card="nextActions"]')).not.toBeNull();
    expect(host.querySelector('.mode-stop')).not.toBeNull();
  });

  it('pauses Layout background PaneSlot and preserves composer draft across tab switches', () => {
    const store = makeFixtureStore();
    const services = makeServices(store);

    // Use a Conversation-backed provider on p-3 so log entries render directly inside PaneSlot -> PaneView -> Conversation.
    const s3Base = store.getState().snapshot!.sessions.find((s) => s.id === 'p-3')!;
    store.dispatch({
      kind: 'delta',
      sessions: [{ id: 'p-3', session: { ...s3Base, provider: 'antigravity' } }],
      removed: [],
    });

    // Start with p-3 selected in left tab group g-1, mount Layout, type a draft in p-3, then switch to p-1 so p-3 is hidden.
    store.dispatch({ kind: 'shell', shell: makeShell({ selectedInLeft: 'p-3' }) });
    store.dispatch({ kind: 'choose', paneId: 'p-3' });

    const host = mount(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(Layout, { layout: store.getState().shell!.layout! }),
      ),
    );

    const p3Slot = host.querySelector('[data-pane-id="p-3"]')!;
    expect(p3Slot.classList.contains('hidden')).toBe(false);
    expect(p3Slot.querySelector('[data-entry-id="p-3-e1"]')).not.toBeNull();
    const p3Input = p3Slot.querySelector<HTMLTextAreaElement>('[data-testid="composer-input"]')!;
    act(() => {
      const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
      setter.call(p3Input, 'draft kept while hidden');
      p3Input.dispatchEvent(new Event('input', { bubbles: true }));
    });

    // Switch to p-1: p-3 stays mounted & hidden
    act(() => {
      store.dispatch({ kind: 'choose', paneId: 'p-1' });
    });
    expect(p3Slot.classList.contains('hidden')).toBe(true);

    // Dispatch a delta to hidden p-3: DOM inside hidden p-3 does not update while hidden!
    act(() => {
      store.dispatch({
        kind: 'delta',
        sessions: [{ id: 'p-3', logs: { added: [makeEntry('p-3-e5', 'assistant', 'arrived while hidden')] } }],
        removed: [],
      });
    });
    expect(p3Slot.querySelector('[data-entry-id="p-3-e5"]')).toBeNull();

    // Switch back to p-3: catches up immediately AND keeps the typed draft!
    act(() => {
      store.dispatch({ kind: 'choose', paneId: 'p-3' });
    });
    expect(p3Slot.classList.contains('hidden')).toBe(false);
    expect(p3Slot.querySelector('[data-entry-id="p-3-e5"]')).not.toBeNull();
    expect(p3Slot.querySelector<HTMLTextAreaElement>('[data-testid="composer-input"]')!.value).toBe('draft kept while hidden');
  });

  it('refreshes a previously inactive loop clock before its first interval (MC-555)', () => {
    vi.useFakeTimers();
    function Clock({ active }: { active: boolean }) {
      return createElement('time', null, useNow(active, 15_000));
    }
    const host = mount(createElement(Clock, { active: false }));
    const initial = host.textContent;
    act(() => { vi.advanceTimersByTime(30_000); });
    expect(host.textContent).toBe(initial);
    act(() => roots[0]!.root.render(createElement(Clock, { active: true })));
    expect(host.textContent).toBe(String(Date.now()));
  });

  it('pauses useNow silently while document is hidden and resumes on show', () => {
    vi.useFakeTimers();
    let ticks = 0;
    function Ticker() {
      useNow(true, 1000);
      ticks += 1;
      return null;
    }

    const origHidden = Object.getOwnPropertyDescriptor(Document.prototype, 'hidden');
    const origVis = Object.getOwnPropertyDescriptor(Document.prototype, 'visibilityState');
    let hidden = false;
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => (hidden ? 'hidden' : 'visible') });

    try {
      mount(createElement(Ticker));
      ticks = 0;

      // Hide the document: 0 re-renders on hide and 0 ticks across 5 x 1s.
      hidden = true;
      act(() => {
        document.dispatchEvent(new Event('visibilitychange'));
      });
      for (let i = 0; i < 5; i += 1) {
        act(() => {
          vi.advanceTimersByTime(1000);
        });
      }
      expect(ticks).toBe(0);

      // Show the document: immediately updates once and resumes interval ticking.
      hidden = false;
      act(() => {
        document.dispatchEvent(new Event('visibilitychange'));
      });
      expect(ticks).toBe(1);
      act(() => {
        vi.advanceTimersByTime(1000);
      });
      expect(ticks).toBe(2);
    } finally {
      if (origHidden) Object.defineProperty(document, 'hidden', origHidden);
      else delete (document as { hidden?: unknown }).hidden;
      if (origVis) Object.defineProperty(document, 'visibilityState', origVis);
      else delete (document as { visibilityState?: unknown }).visibilityState;
    }
  });

  it('pauses hidden PaneView Clock and WorktreeBar polls, and skips unrelated shell pushes', () => {
    vi.useFakeTimers();
    const store = makeFixtureStore();
    let pollCalls = 0;
    const services = makeServices(store, (method) => {
      if (method === 'paneWorktreeStatus') pollCalls += 1;
    });
    const counter = new RenderCounter();
    const s1 = makeSession('p-1', 'ws-1', {
      status: 'running',
      runTiming: { startedAt: new Date(Date.now() - 5000).toISOString() } as RunSession['runTiming'],
      paneWorktree: { branch: 'feat/test', baseBranch: 'main', path: '/tmp/wt', port: 3000 } as unknown as RunSession['paneWorktree'],
    });
    store.dispatch({
      kind: 'delta',
      sessions: [{ id: 'p-1', session: s1 }],
      removed: [],
    });
    store.dispatch({
      kind: 'composer',
      state: makeComposerState('p-1', { header: { word: 'Running', tone: 'run', timed: true, rest: '', help: '' } }),
    });
    const shellWithMirror = makeShell();
    shellWithMirror.panes[0] = {
      ...shellWithMirror.panes[0]!,
      mirror: { badge: 'Remote', state: 'ok', tone: 'run', help: 'help' },
    };
    store.dispatch({ kind: 'shell', shell: shellWithMirror });

    mount(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(
          PaneShownContext.Provider,
          { value: false },
          createElement(Profiler, { id: 'HiddenPaneA', onRender: counter.onRender }, createElement(PaneView, { session: s1 })),
          createElement(Profiler, { id: 'HiddenWorktreeBar', onRender: counter.onRender }, createElement(WorktreeBar, { session: s1 })),
        ),
        createElement(Profiler, { id: 'WorkspaceHeader', onRender: counter.onRender }, createElement(WorkspaceHeader, { header: shellWithMirror.header!, counts: shellWithMirror.workspaces[0]!.counts, layoutMode: 'columns' })),
      ),
    );

    counter.reset();
    pollCalls = 0;

    // Unrelated shell push to p-2 (cloned mirror object on p-1, as host JSON produces)
    const nextShell = makeShell({ pane2Meta: 'running', pane2Tone: 'run' });
    nextShell.panes[0] = {
      ...nextShell.panes[0]!,
      mirror: { badge: 'Remote', state: 'ok', tone: 'run', help: 'help' },
    };
    act(() => {
      store.dispatch({ kind: 'shell', shell: nextShell });
    });
    expect(counter.get('HiddenPaneA')).toBe(0);
    expect(counter.get('HiddenWorktreeBar')).toBe(0);
    expect(counter.get('WorkspaceHeader')).toBe(0);

    // Advance 3 x 1s (Clock) and 20s (WorktreeBar poll) while hidden
    counter.reset();
    for (let i = 0; i < 3; i += 1) {
      act(() => { vi.advanceTimersByTime(1000); });
    }
    expect(counter.get('HiddenPaneA')).toBe(0);
    act(() => { vi.advanceTimersByTime(20_000); });
    expect(pollCalls).toBe(0);
  });

  it('unsubscribes Cards initial-load listener once bridge call resolves (no subscriber leak)', async () => {
    const store = makeFixtureStore();
    const services = makeServices(store);
    const beforeListeners = (store as unknown as { listeners: Set<() => void> }).listeners.size;
    mount(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(Cards, { paneId: 'p-1' }),
      ),
    );
    await act(async () => {
      await Promise.resolve();
    });
    const afterLoadListeners = (store as unknown as { listeners: Set<() => void> }).listeners.size;
    // Exactly 1 listener remains (usePaneStoreSelector), not 2.
    expect(afterLoadListeners - beforeListeners).toBe(1);
  });

function makeLoopRecord(overrides: Partial<LoopRecord> = {}): LoopRecord {
  return {
    id: 'loop-1',
    paneId: 'p-1',
    workspaceId: 'ws-1',
    title: 'Ship release',
    goal: 'Ship release cleanly',
    state: 'running',
    phase: 'verify',
    criteria: [],
    limits: { maxIterations: 5, maxMinutes: 30, maxCostUsd: 5 },
    iterations: [],
    guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
    costUsd: 0,
    startedAt: '2026-12-10T00:00:00Z',
    ...overrides,
  };
}

  it('closes LoopDetail cleanly after opening a loop (review #1a)', () => {
    const store = makeFixtureStore();
    const loop = makeLoopRecord({ id: 'loop-1', paneId: 'p-1' });
    store.dispatch({ kind: 'loops', enabled: true, loops: [loop] });
    const services = makeServices(store);

    const host = mount(
      createElement(ServicesContext.Provider, { value: services }, createElement(Shell)),
    );
    expect(host.querySelector('[data-testid="loop-detail"]')).toBeNull();

    act(() => {
      openLoopDetail('loop-1');
    });
    expect(host.querySelector('[data-testid="loop-detail"]')).not.toBeNull();

    act(() => {
      closeLoopDetail();
    });
    expect(host.querySelector('[data-testid="loop-detail"]')).toBeNull();
    expect(host.querySelector('[data-testid="layout"]')).not.toBeNull();
  });

  it('a background loop\'s progress draws its own sidebar row, not the other rows or the shell (MC-544)', () => {
    // The clock's initial read and immediate tick can land in the same millisecond (MC-555).
    vi.useFakeTimers({ toFake: ['Date'] });
    const store = makeFixtureStore();
    const tick = (step: string) => store.dispatch({
      kind: 'loops',
      enabled: true,
      loops: [makeLoopRecord({ id: 'loop-4', paneId: 'p-4', progress: { step, since: new Date().toISOString() } as LoopRecord['progress'] })],
    });
    tick('build');
    let rows = 0;
    const services = { ...makeServices(store), t: (key: string) => { if (key === 'tooltip.sidebar.paneRowHint') rows += 1; return key; } } as unknown as AppServices;
    mount(createElement(ServicesContext.Provider, { value: services }, createElement(Sidebar)));
    rows = 0;
    act(() => tick('judge'));
    expect(rows).toBe(1);

    // Without its sidebar (collapsed) nothing the shell draws shows this loop.
    store.dispatch({ kind: 'snapshot', snapshot: { ...store.getState().snapshot!, sidebarCollapsed: true } });
    const counter = new RenderCounter();
    mount(createElement(ServicesContext.Provider, { value: services }, createElement(Profiler, { id: 'Shell', onRender: counter.onRender }, createElement(Shell))));
    counter.reset();
    act(() => tick('recheck'));
    expect(counter.get('Shell')).toBe(0);
  });

  it.each([
    ['mighty:open-git-workbench', 'gitWorkbenchStatus', () => import('../git/GitWorkbenchPanel')],
    ['mighty:open-tasks', 'repoTasksList', () => import('../tasks/TaskRunnerPanel')],
  ] as const)('%s works on the workspace\'s own folder when it names no pane, on the active pane when it says nothing (MC-544)', async (event, method, panel) => {
    await panel();
    const asked: unknown[] = [];
    const store = makeFixtureStore();
    mount(createElement(ServicesContext.Provider, { value: makeServices(store, (name, args) => { if (name === method) asked.push(args); }) }, createElement(Shell)));
    for (const [detail, paneId] of [[{ workspaceId: 'ws-1', paneId: null }, null], [{ workspaceId: 'ws-1' }, 'p-1'], [{ workspaceId: 'ws-1', paneId: 'p-2' }, 'p-2']] as const) {
      asked.length = 0;
      await act(async () => { window.dispatchEvent(new CustomEvent(event, { detail })); });
      await vi.waitFor(() => expect(asked.length).toBeGreaterThan(0));
      expect(asked[0]).toEqual({ workspaceId: 'ws-1', paneId });
    }
  });

  it('hides sidebar "in bots" / "in loops" search buttons immediately when search box is cleared (review #1b)', () => {
    const store = makeFixtureStore();
    const shell = makeShell();
    shell.bots = [{ id: 'p-1', handle: 'alpha-bot', workspaceId: 'ws-1', workspace: 'Project A' }];
    store.dispatch({ kind: 'shell', shell });
    store.dispatch({
      kind: 'loops',
      enabled: true,
      loops: [makeLoopRecord({ id: 'loop-alpha', paneId: 'p-2', title: 'alpha loop', goal: 'alpha loop task' })],
    });
    const services = makeServices(store);

    const host = mount(
      createElement(ServicesContext.Provider, { value: services }, createElement(Sidebar)),
    );
    const input = host.querySelector<HTMLInputElement>('#' + sidebarSearchId)!;
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;

    act(() => {
      setValue.call(input, 'alpha');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(host.querySelector('[data-testid="sidebar-search-in-bots"]')).not.toBeNull();
    expect(host.querySelector('[data-testid="sidebar-search-in-loops"]')).not.toBeNull();

    act(() => {
      setValue.call(input, '');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(host.querySelector('[data-testid="sidebar-search-in-bots"]')).toBeNull();
    expect(host.querySelector('[data-testid="sidebar-search-in-loops"]')).toBeNull();
  });

  it('re-focuses TerminalView when its tab becomes shown again after being hidden (review #1c)', () => {
    const store = makeFixtureStore();
    const termSession = makeSession('term-1', 'ws-1', { kind: 'shell' });
    store.dispatch({
      kind: 'delta',
      sessions: [{ id: 'term-1', session: termSession }],
      removed: [],
    });
    store.dispatch({ kind: 'choose', paneId: 'term-1' });
    const services = makeServices(store);

    const focusSpy = vi.fn();
    const termRoot = document.createElement('div');
    const fakeEntry: TerminalEntry = {
      terminal: { focus: focusSpy } as unknown as TerminalEntry['terminal'],
      fit: { fit: () => {} } as unknown as TerminalEntry['fit'],
      root: termRoot,
      opened: true,
      footer: { available: true, shell: true, restart: false, restartEnabled: false, engine: 'xterm', title: 'sh', directory: '/tmp', grid: '80x24' },
      footerListeners: new Set(),
      send: () => {},
      dispose: () => {},
    };
    terminalEntries.set('term-1', fakeEntry);

    const prevHasFocus = document.hasFocus;
    document.hasFocus = () => true;

    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    roots.push({ root, host });

    const renderView = (shown: boolean) =>
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(PaneShownContext.Provider, { value: shown }, createElement(TerminalView, { session: termSession })),
      );

    try {
      act(() => root.render(renderView(true)));
      // Attach the terminal's root inside .terminal-host as mountTerminal does.
      const terminalHost = host.querySelector('.terminal-host')!;
      terminalHost.appendChild(termRoot);

      // Hide tab, then show it again: TerminalKeyboard must observe live: true -> false -> true and call focus().
      focusSpy.mockClear();
      act(() => root.render(renderView(false)));
      expect(focusSpy).not.toHaveBeenCalled();

      act(() => root.render(renderView(true)));
      expect(focusSpy).toHaveBeenCalledTimes(1);
    } finally {
      document.hasFocus = prevHasFocus;
      terminalEntries.delete('term-1');
    }
  });

  // MC-292: every agent pane speaks, the ones that show the Mighty view (Claude, Codex, …) as well as the conversation's.
  for (const provider of ['antigravity', 'claude', 'codex'] as const) it(`speaks finished ${provider} answers even when the pane is hidden in a background tab (review #2)`, () => {
    const store = makeFixtureStore();
    const snap = store.getState().snapshot!;
    const p3Running = makeSession('p-3', 'ws-1', {
      provider,
      status: 'running',
      logs: [makeEntry('p-3-u1', 'user', 'tell me the answer')],
    });
    store.dispatch({
      kind: 'snapshot',
      snapshot: {
        ...snap,
        voiceReadAloud: true,
        voiceLanguage: 'en-US',
        sessions: snap.sessions.map((s) => (s.id === 'p-3' ? p3Running : s)),
      } as AppSnapshot,
    });
    store.dispatch({ kind: 'shell', shell: makeShell({ selectedInLeft: 'p-3' }) });
    store.dispatch({ kind: 'choose', paneId: 'p-3' });

    const spoken: string[] = [];
    setTestSpeechSynthesisDriver({
      speak(text) {
        spoken.push(text);
        return true;
      },
      cancel() {},
    });

    const services = makeServices(store);
    try {
      const host = mount(
        createElement(
          ServicesContext.Provider,
          { value: services },
          createElement(Layout, { layout: store.getState().shell!.layout! }),
        ),
      );
      const p3Slot = host.querySelector('[data-pane-id="p-3"]')!;
      expect(p3Slot.classList.contains('hidden')).toBe(false);

      // Switch to p-1 so p-3 is hidden behind it in the tab group.
      act(() => {
        store.dispatch({ kind: 'choose', paneId: 'p-1' });
      });
      expect(p3Slot.classList.contains('hidden')).toBe(true);

      // Complete p-3 while hidden, then start another run while still hidden (running -> completed -> running).
      act(() => {
        store.dispatch({
          kind: 'delta',
          sessions: [{
            id: 'p-3',
            set: { status: 'completed' },
            logs: { added: [makeEntry('p-3-a1', 'assistant', 'The answer is forty two.')] },
          }],
          removed: [],
        });
      });
      expect(spoken).toEqual(['The answer is forty two.']);

      // Transition back to running while hidden, then complete a second turn while hidden.
      act(() => {
        store.dispatch({
          kind: 'delta',
          sessions: [{
            id: 'p-3',
            set: { status: 'running' },
            logs: { added: [makeEntry('p-3-u2', 'user', 'next question')] },
          }],
          removed: [],
        });
      });
      act(() => {
        store.dispatch({
          kind: 'delta',
          sessions: [{
            id: 'p-3',
            set: { status: 'completed' },
            logs: { added: [makeEntry('p-3-a2', 'assistant', 'Second answer ready.')] },
          }],
          removed: [],
        });
      });
      expect(spoken).toEqual(['The answer is forty two.', 'Second answer ready.']);
    } finally {
      act(() => setTestSpeechSynthesisDriver(undefined));
    }
  });

  // MC-292: a pane that closes stops only the answer it is reading, never another pane's.
  it('closing another pane keeps reading the answer; closing the reading pane stops it', () => {
    const store = makeFixtureStore();
    const snap = store.getState().snapshot!;
    const reading = makeSession('p-1', 'ws-1', { provider: 'antigravity', status: 'running', logs: [makeEntry('p-1-u1', 'user', 'q')] });
    const other = makeSession('p-2', 'ws-1', { provider: 'antigravity' });
    store.dispatch({
      kind: 'snapshot',
      snapshot: { ...snap, voiceReadAloud: true, voiceLanguage: 'en-US', sessions: [reading, other, ...snap.sessions.slice(2)] } as AppSnapshot,
    });
    let cancels = 0;
    setTestSpeechSynthesisDriver({
      speak() {
        return true;
      },
      cancel() {
        cancels += 1;
      },
    });
    try {
      const host = mount(createElement(ServicesContext.Provider, { value: makeServices(store) }, createElement(Layout, { layout: store.getState().shell!.layout! })));
      expect(host.querySelector('[data-pane-id="p-2"] [data-testid="conversation"]')).not.toBeNull();
      act(() => {
        store.dispatch({
          kind: 'delta',
          sessions: [{ id: 'p-1', set: { status: 'completed' }, logs: { added: [makeEntry('p-1-a1', 'assistant', 'The answer is forty two.')] } }],
          removed: [],
        });
      });
      expect(isReadingAloud()).toBe(true);
      const cancelsBefore = cancels;

      act(() => {
        store.dispatch({ kind: 'delta', sessions: [], removed: ['p-2'] });
      });
      expect(host.querySelector('[data-pane-id="p-2"]')).toBeNull();
      expect(isReadingAloud()).toBe(true);
      expect(cancels).toBe(cancelsBefore);

      act(() => {
        store.dispatch({ kind: 'delta', sessions: [], removed: ['p-1'] });
      });
      expect(isReadingAloud()).toBe(false);
    } finally {
      act(() => setTestSpeechSynthesisDriver(undefined));
    }
  });
});
