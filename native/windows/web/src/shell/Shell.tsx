// The window (spec section 1): the sidebar column with its grip, and the detail column of banners, workspace header, the
// panes (layout, dashboard, welcome or the empty-panes invitation) and the status bar; the menus, the dialogs and the
// window's shortcuts (section 8) over them.
import { lazy, memo, Suspense, useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import type { ShellModel } from './types';
import { escapeCssAttr } from '../app/cssEscape';
import { ErrorBoundary } from '../app/ErrorBoundary';
import { useJarvisWindow } from '../jarvis/fullscreen';
import { hostCapabilities } from '../slot/host';
import { useJarvisMode } from '../jarvis/ModeSwitch';
import { toggleMode } from '../jarvis/mode';
import { Dashboard, EmptyPanes, Welcome } from '../dashboard/Dashboard';
import { useWatchFailures } from '../dashboard/seenFailures';
import { Dialogs } from '../dialogs/Dialogs';
import { Layout } from '../layout/Layout';
import { dragSlack, layoutMetrics } from '../layout/geometry';
import { Banners, StatusBar, WorkspaceHeader } from './Chrome';
import { MenuHost } from './parts';
import { macShortcutAction, shortcutAction } from './shortcuts';
import { macHost, useMenu } from './menu';
import { switchSidebarTab } from './botTab';
import { BotWizardHost } from './BotWizard';
import { BotHomeHost } from './BotHome';
import { ReportBoxHost } from './ReportBox';
import { BotMemoryHost } from './BotMemory';
import { Sidebar, sidebarSearchId } from './Sidebar';
import { toggleReview, useReviewOpen } from '../review/queue';
import { LoopCreateHost } from '../loops/LoopCreateSheet';
import { LoopDetail } from '../loops/LoopDetail';
import { RemoteLoopDetail } from '../loops/RemoteLoopDetail';
import { findRemoteLoop } from '../loops/remote';
import { closeLoopDetailEvent, openLoopDetailEvent } from '../loops/events';
import type { LoopListAnswer, RemoteLoopGroup } from '../loops/types';
import { startInitialLoopSync, startLoopResync } from './loopSync';
import { pruneClosedTerminals } from '../panes/terminal/entries';
import { watchStorePaneCleanup } from '../pictures/paneCleanup';
import { closeBotBoardEvent, openBotBoardEvent } from './botOpen';
import { openUsageReportEvent } from './usageOpen';

const LazyBotBoard = lazy(() => import('./BotBoard').then((m) => ({ default: m.BotBoard })));
const LazyJarvis = lazy(() => import('../jarvis/JarvisDashboard'));
const LazySurfaces = lazy(() => import('../native/Surfaces').then((m) => ({ default: m.Surfaces })));
const LazyReviewPanel = lazy(() => import('../review/ReviewPanel').then((m) => ({ default: m.ReviewPanel })));
const LazyPictureViewer = lazy(() => import('../pictures/PictureViewer').then((m) => ({ default: m.PictureViewer })));
const LazyUsageReportPanel = lazy(() => import('./UsageReportPanel').then((m) => ({ default: m.UsageReportPanel })));
const LazyIssuePickerPanel = lazy(() => import('../integrations/IssuePickerPanel').then((m) => ({ default: m.IssuePickerPanel })));
const LazyGitWorkbenchPanel = lazy(() => import('../git/GitWorkbenchPanel').then((m) => ({ default: m.GitWorkbenchPanel })));
const LazyTaskRunnerPanel = lazy(() => import('../tasks/TaskRunnerPanel').then((m) => ({ default: m.TaskRunnerPanel })));
const LazyAgentContextPanel = lazy(() => import('../context/AgentContextPanel').then((m) => ({ default: m.AgentContextPanel })));
const LazySandboxPanel = lazy(() => import('../sandbox/SandboxPanel').then((m) => ({ default: m.SandboxPanel })));
const LazySharedMemoryPanel = lazy(() => import('../memory/SharedMemoryPanel').then((m) => ({ default: m.SharedMemoryPanel })));
const LazyComparePicker = lazy(() => import('../compare/ComparePicker').then((m) => ({ default: m.ComparePicker })));
const LazyComparePanel = lazy(() => import('../compare/ComparePanel').then((m) => ({ default: m.ComparePanel })));

const Grip = memo(function Grip({ width, setLive }: { width: number; setLive: (width: number | null) => void }) {
  const { t, bridge } = useServices();
  const press = useRef<{ start: number; width: number; moved: boolean; now: number } | null>(null);
  const down = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.currentTarget.setPointerCapture(event.pointerId);
    press.current = { start: event.clientX, width, moved: false, now: width };
  };
  const move = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = press.current;
    if (!drag) return;
    const travel = event.clientX - drag.start;
    if (!drag.moved && Math.abs(travel) < dragSlack) return;
    drag.moved = true;
    const proposed = drag.width + travel;
    // Below the fold threshold the sidebar folds; the saved width stays the one from before the drag.
    if (proposed < layoutMetrics.sidebarFoldThreshold) {
      press.current = null; setLive(null);
      void bridge.call('setSidebarCollapsed', { collapsed: true }).catch(() => {});
      return;
    }
    drag.now = Math.min(Math.max(proposed, layoutMetrics.sidebarMin), layoutMetrics.sidebarMax);
    setLive(drag.now);
  };
  const up = () => {
    const drag = press.current; press.current = null;
    if (!drag?.moved) return;
    void bridge.call('setSidebarWidth', { width: drag.now }).catch(() => {}).finally(() => setLive(null));
  };
  const key = (event: ReactKeyboardEvent) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    const next = Math.min(Math.max(width + (event.key === 'ArrowRight' ? 10 : -10), layoutMetrics.sidebarMin), layoutMetrics.sidebarMax);
    void bridge.call('setSidebarWidth', { width: next }).catch(() => {});
  };
  return (
    <div className="sidebar-grip" role="separator" aria-orientation="vertical" tabIndex={0} aria-label={t('sidebar.resize')} title={t('sidebar.resizeTooltip')}
      aria-valuenow={width} aria-valuemin={layoutMetrics.sidebarMin} aria-valuemax={layoutMetrics.sidebarMax} data-testid="sidebar-grip"
      onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={() => { press.current = null; setLive(null); }} onKeyDown={key}
      onDoubleClick={() => void bridge.call('setSidebarWidth', { width: layoutMetrics.sidebarDefault }).catch(() => {})} />
  );
});

/** The window's shortcuts: the host's WinUI accelerators are cleared in web mode, so the page answers them. */
function useShortcuts(blocked: boolean, jarvis: boolean) {
  const { bridge, store } = useServices();
  const blockedRef = useRef(blocked);
  blockedRef.current = blocked;
  useEffect(() => {
    const call = (method: string, args?: unknown) => void bridge.call(method, args).catch(() => {});
    const key = (event: KeyboardEvent) => {
      // The Mac in the Rust host (D9): ⌘ is the modifier, and a Ctrl key is the text field's.
      const shortcut = import.meta.env.MODE === 'tauri' && macHost() ? macShortcutAction : shortcutAction;
      const action = shortcut(event, hostCapabilities()?.jarvisBeta);
      const snapshot = store.getState().snapshot;
      if (!action || (jarvis && action !== 'toggleJarvis' && action !== 'help') || (blockedRef.current && action !== 'help') || !snapshot) return;
      if (action === 'tabLoops' && !store.getState().loops.enabled) return;
      if (action === 'tabBots' && snapshot.botsEnabled === false) return;
      event.preventDefault();
      switch (action) {
        case 'toggleJarvis': if (!event.repeat && !event.isComposing) toggleMode(); return;
        case 'openFolder': return call('pickFolder');
        case 'newPane': return call('newPane', { kind: 'claude' });
        case 'newShell': return call('newPane', { kind: 'shell' });
        case 'toggleSidebar': return call('setSidebarCollapsed', { collapsed: !snapshot.sidebarCollapsed });
        case 'search': {
          const focus = () => { const field = document.getElementById(sidebarSearchId) as HTMLInputElement | null; field?.focus(); field?.select(); };
          if (snapshot.sidebarCollapsed) void bridge.call('setSidebarCollapsed', { collapsed: false }).then(() => requestAnimationFrame(focus), () => {});
          else focus();
          return;
        }
        case 'settings': return call('openSettings');
        case 'files': return call('openFiles', {});
        case 'conversationSearch': return call('openConversationSearch', {});
        case 'reviewQueue': return toggleReview();
        case 'nextAttention': return call('attentionNext');
        case 'help': return call('openHelp');
        case 'textLarger': return call('textSize', { step: 1 });
        case 'textSmaller': return call('textSize', { step: -1 });
        case 'textReset': return call('textSize', { step: 0 });
        case 'tabWorkspaces': case 'tabBots': case 'tabLoops': {
          // MC-68 / MC-119: the sidebar's tab, the sidebar shown first when it is collapsed.
          if (snapshot.sidebarCollapsed) call('setSidebarCollapsed', { collapsed: false });
          return switchSidebarTab(action === 'tabLoops' ? 'loops' : action === 'tabBots' ? 'bots' : 'workspaces');
        }
      }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [bridge, store, jarvis]);
}

export function resolveEventPaneId(detailPaneId: string | null | undefined, activePaneId: string | null): string | null {
  return detailPaneId !== undefined ? detailPaneId : activePaneId;
}

export function Shell() {
  const { t, bridge, store } = useServices();
  const [selectedLoopId, setSelectedLoopId] = useState<string | null>(null);
  // MC-577: 봇 현황 takes the centre (over 작업 현황 too) until a pane, a loop or 작업 현황 is asked for.
  const [botBoard, setBotBoard] = useState(false);
  const {
    hasSnapshot, collapsed, savedWidth, hasWorkspaces, snapshotLayout, hasShell, dashboard,
    shellHeader, headerCounts, shellLayout, setupNeeded, selected, hasNatives, hasPicture, blocked,
  } = useStoreSelector(
    (state) => ({
      hasSnapshot: state.snapshot !== null,
      collapsed: state.snapshot?.sidebarCollapsed ?? false,
      savedWidth: state.snapshot?.sidebarWidth ?? layoutMetrics.sidebarDefault,
      hasWorkspaces: (state.snapshot?.workspaces.length ?? 0) > 0,
      snapshotLayout: state.snapshot?.layout ?? 'grid',
      hasShell: state.shell !== null,
      dashboard: state.shell?.dashboard,
      shellHeader: state.shell?.header,
      headerCounts: state.shell?.header ? state.shell.workspaces.find((w) => w.id === state.shell?.header?.id)?.counts : undefined,
      shellLayout: state.shell?.layout,
      setupNeeded: state.shell?.setupNeeded ?? false,
      selected: state.selected,
      hasNatives: state.natives.length > 0,
      hasPicture: state.picture !== undefined,
      blocked: state.dialogs.length > 0 || state.natives.length > 0 || state.picture !== undefined || (state.shell?.dialogOpen ?? false),
    }),
    shallowEqual,
  );
  // Subscribe only to the currently open loop (if any) so background loop progress ticks never re-render Shell.
  const selectedLoop = useStoreSelector(
    (state) => (selectedLoopId ? state.loops.loops.find((l) => l.id === selectedLoopId && (state.loops.enabled || l.state === 'running')) ?? null : null),
    Object.is,
    selectedLoopId === null,
  );
  // MC-293: a connected computer's loop, opened from its group in the loops tab.
  const selectedRemote = useStoreSelector(
    (state) => findRemoteLoop(state.remoteLoops, selectedLoopId),
    (a, b) => a === b || (a !== null && b !== null && a.group === b.group && a.loop === b.loop),
    selectedLoopId === null,
  );
  useEffect(() => {
    const onOpenLoop = (event: Event) => {
      const id = (event as CustomEvent<string>).detail;
      if (id) { setSelectedLoopId(id); setBotBoard(false); }
    };
    // What closes a loop's detail (a pane chosen, 작업 현황) wants the centre for itself.
    const onCloseLoop = () => { setSelectedLoopId(null); setBotBoard(false); };
    const onOpenBoard = () => { setSelectedLoopId(null); setBotBoard(true); };
    const onCloseBoard = () => setBotBoard(false);
    window.addEventListener(openLoopDetailEvent, onOpenLoop);
    window.addEventListener(closeLoopDetailEvent, onCloseLoop);
    window.addEventListener(openBotBoardEvent, onOpenBoard);
    window.addEventListener(closeBotBoardEvent, onCloseBoard);
    return () => {
      window.removeEventListener(openLoopDetailEvent, onOpenLoop);
      window.removeEventListener(closeLoopDetailEvent, onCloseLoop);
      window.removeEventListener(openBotBoardEvent, onOpenBoard);
      window.removeEventListener(closeBotBoardEvent, onCloseBoard);
    };
  }, []);
  // A pane chosen or selected from anywhere else, and 작업 현황 shown from the menu, take the centre back.
  const dashboardShown = dashboard !== undefined;
  const beneath = useRef({ selected, dashboardShown });
  useEffect(() => {
    const before = beneath.current;
    beneath.current = { selected, dashboardShown };
    if (before.selected !== selected || (dashboardShown && !before.dashboardShown)) setBotBoard(false);
  }, [selected, dashboardShown]);
  // Prune closed xterm entries only when the sessions list reference changes and at least one session id disappeared.
  useEffect(() => {
    let prevSessions = store.getState().snapshot?.sessions;
    let prevIds = prevSessions ? prevSessions.map((pane) => pane.id) : null;
    return store.subscribe(() => {
      const sessions = store.getState().snapshot?.sessions;
      if (!sessions || sessions === prevSessions) return;
      prevSessions = sessions;
      const alive = new Set(sessions.map((pane) => pane.id));
      const hadRemoval = prevIds !== null && prevIds.some((id) => !alive.has(id));
      prevIds = [...alive];
      if (hadRemoval) pruneClosedTerminals(alive);
    });
  }, [store]);
  // MC-298 step 5: a closed pane's page-side caches (coloured code, object URLs, fold states) go also when no Mighty view is mounted.
  useEffect(() => watchStorePaneCleanup(store), [store]);
  // MC-585: today's failure of the pane in front is looked at, so 지금 and 작업 현황 stop asking for it.
  useWatchFailures(botBoard || selectedLoopId !== null);
  const reviewOpen = useReviewOpen();
  const [live, setLive] = useState<number | null>(null);
  const [usageOpen, setUsageOpen] = useState(false);
  const [usageReportOpen, setUsageReportOpen] = useState(false);
  const [issuePickerState, setIssuePickerState] = useState<{ open: boolean; workspaceId: string | null; paneId: string | null; settingsOpen: boolean }>({
    open: false,
    workspaceId: null,
    paneId: null,
    settingsOpen: false,
  });
  const [gitWorkbenchState, setGitWorkbenchState] = useState<{ open: boolean; workspaceId: string | null; paneId: string | null; tab: 'changes' | 'checks' }>({
    open: false,
    workspaceId: null,
    paneId: null,
    tab: 'changes',
  });
  const [taskRunnerState, setTaskRunnerState] = useState<{ open: boolean; workspaceId: string | null; paneId: string | null }>({
    open: false,
    workspaceId: null,
    paneId: null,
  });
  const [agentContextState, setAgentContextState] = useState<{ open: boolean; workspaceId: string | null; paneId?: string | null; tab?: 'instructions' | 'mcp' }>({
    open: false,
    workspaceId: null,
  });
  const [sandboxState, setSandboxState] = useState<{ open: boolean; workspaceId: string | null }>({ open: false, workspaceId: null });
  const [sharedMemoryState, setSharedMemoryState] = useState<{ open: boolean; workspaceId: string | null; draft?: string }>({
    open: false,
    workspaceId: null,
  });
  // MC-29: 비교 실행's picker (from the composer's send menus) and its compare view (the picker's start, a sidebar card).
  const [comparePicker, setComparePicker] = useState<{ paneId: string; text: string } | null>(null);
  const [compareView, setCompareView] = useState<{ paneId: string; compareId: string } | null>(null);
  useEffect(() => {
    const onPicker = (event: Event) => {
      const detail = (event as CustomEvent<{ paneId?: string; text?: string }>).detail;
      if (detail?.paneId) setComparePicker({ paneId: detail.paneId, text: detail.text ?? '' });
    };
    const onView = (event: Event) => {
      const detail = (event as CustomEvent<{ paneId?: string; compareId?: string }>).detail;
      if (detail?.paneId && detail.compareId) setCompareView({ paneId: detail.paneId, compareId: detail.compareId });
    };
    window.addEventListener('mighty:open-compare-picker', onPicker);
    window.addEventListener('mighty:open-compare', onView);
    return () => {
      window.removeEventListener('mighty:open-compare-picker', onPicker);
      window.removeEventListener('mighty:open-compare', onView);
    };
  }, []);
  const anyPanelNeedsActive = issuePickerState.open || gitWorkbenchState.open || taskRunnerState.open || agentContextState.open || sharedMemoryState.open || sandboxState.open;
  const activeWorkspaceId = useStoreSelector(
    (state) => state.snapshot?.activeWorkspaceId ?? null,
    Object.is,
    !anyPanelNeedsActive,
  );
  const activePaneId = useStoreSelector(
    (state) => {
      const id = state.snapshot?.activeSessionId;
      const pane = id ? state.snapshot?.sessions.find((s) => s.id === id) : undefined;
      return pane && pane.kind !== 'shell' ? pane.id : null;
    },
    Object.is,
    !anyPanelNeedsActive,
  );
  const openUsage = useCallback(() => setUsageOpen(true), []);
  const closeUsage = useCallback((open: boolean) => setUsageOpen(open), []);
  const openUsageReportFromMenu = useCallback((open: boolean) => setUsageReportOpen(open), []);
  // MC-492: 사용 내역 보기 (the bot home's budget card and head) opens the same usage report.
  useEffect(() => {
    const open = () => setUsageReportOpen(true);
    window.addEventListener(openUsageReportEvent, open);
    return () => window.removeEventListener(openUsageReportEvent, open);
  }, []);
  useEffect(() => {
    const currentWorkspaceId = () => store.getState().snapshot?.activeWorkspaceId ?? null;
    const currentPaneId = () => {
      const snap = store.getState().snapshot;
      const id = snap?.activeSessionId;
      const pane = id ? snap?.sessions.find((s) => s.id === id) : undefined;
      return pane && pane.kind !== 'shell' ? pane.id : null;
    };
    const onOpenIssues = (event: Event) => {
      const detail = (event as CustomEvent<{ workspaceId?: string | null; paneId?: string | null; settingsOpen?: boolean }>).detail;
      setIssuePickerState({
        open: true,
        workspaceId: detail?.workspaceId ?? currentWorkspaceId(),
        paneId: detail?.paneId ?? currentPaneId(),
        settingsOpen: Boolean(detail?.settingsOpen),
      });
    };
    const onOpenGit = (event: Event) => {
      const detail = (event as CustomEvent<{ workspaceId?: string | null; paneId?: string | null; tab?: 'changes' | 'checks' }>).detail;
      const activePaneId = currentPaneId();
      setGitWorkbenchState({
        open: true,
        workspaceId: detail?.workspaceId ?? currentWorkspaceId(),
        paneId: detail?.paneId !== undefined ? detail.paneId : activePaneId,
        tab: detail?.tab === 'checks' ? 'checks' : 'changes',
      });
    };
    const onOpenTasks = (event: Event) => {
      const detail = (event as CustomEvent<{ workspaceId?: string | null; paneId?: string | null }>).detail;
      setTaskRunnerState({
        open: true,
        workspaceId: detail?.workspaceId ?? currentWorkspaceId(),
        paneId: resolveEventPaneId(detail?.paneId, currentPaneId()),
      });
    };
    const onOpenContext = (event: Event) => {
      const detail = (event as CustomEvent<{ workspaceId?: string | null; paneId?: string | null; tab?: 'instructions' | 'mcp' }>).detail;
      setAgentContextState({
        open: true,
        paneId: resolveEventPaneId(detail?.paneId, currentPaneId()),
        tab: detail?.tab ?? (detail?.paneId ? 'mcp' : 'instructions'),
        workspaceId: detail?.workspaceId ?? currentWorkspaceId(),
      });
    };
    const onOpenMemory = (event: Event) => {
      const detail = (event as CustomEvent<{ workspaceId?: string | null; draft?: string }>).detail;
      setSharedMemoryState({
        draft: detail?.draft,
        open: true,
        workspaceId: detail?.workspaceId ?? currentWorkspaceId(),
      });
    };
    const onOpenSandbox = (event: Event) => {
      const detail = (event as CustomEvent<{ workspaceId?: string | null }>).detail;
      setSandboxState({ open: true, workspaceId: detail?.workspaceId ?? currentWorkspaceId() });
    };
    const onOpenReport = () => setUsageReportOpen(true);
    window.addEventListener('mighty:open-issues', onOpenIssues);
    window.addEventListener('mighty:open-git-workbench', onOpenGit);
    window.addEventListener('mighty:open-tasks', onOpenTasks);
    window.addEventListener('mighty:open-agent-context', onOpenContext);
    window.addEventListener('mighty:open-shared-memory', onOpenMemory);
    window.addEventListener('mighty:open-usage-report', onOpenReport);
    window.addEventListener('mighty:open-sandbox', onOpenSandbox);
    return () => {
      window.removeEventListener('mighty:open-sandbox', onOpenSandbox);
      window.removeEventListener('mighty:open-issues', onOpenIssues);
      window.removeEventListener('mighty:open-git-workbench', onOpenGit);
      window.removeEventListener('mighty:open-tasks', onOpenTasks);
      window.removeEventListener('mighty:open-agent-context', onOpenContext);
      window.removeEventListener('mighty:open-shared-memory', onOpenMemory);
      window.removeEventListener('mighty:open-usage-report', onOpenReport);
    };
  }, [store]);
  const [loopsGapPending, setLoopsGapPending] = useState(false);
  useEffect(() => {
    void bridge.call('shellState').then((value) => { if (value) store.dispatch({ kind: 'shell', shell: value as ShellModel }); }, () => {});
    // Views open before the page loaded (or loaded again) are sent again without eagerly loading Surfaces.
    void bridge.call('nativeState').catch(() => {});
    // MC-119: read whether loops are enabled and the current loop list on start.
    return startInitialLoopSync({
      callList: () => bridge.call<LoopListAnswer>('loopList', {}),
      getLoops: () => store.getState().loops,
      dispatchLoops: (msg) => store.dispatch(msg),
      onGapCrossed: () => setLoopsGapPending(true),
    });
  }, [bridge, store]);
  // MC-293: the connected computers' loops on start (later ones come as `remoteLoops` pushes).
  useEffect(() => {
    void bridge.call<{ groups: RemoteLoopGroup[] }>('remoteLoopList', {}).then(
      (answer) => { if (answer?.groups) store.dispatch({ kind: 'remoteLoops', groups: answer.groups }); },
      () => {},
    );
  }, [bridge, store]);
  // MC-239: a loops push that did not follow the last one: read the whole list again.
  const loopsNeedResync = useStoreSelector((state) => state.loops.needsResync === true);
  const [loopsResyncRetry, setLoopsResyncRetry] = useState(0);
  useEffect(() => {
    if (!loopsNeedResync && !loopsGapPending) return;
    return startLoopResync({
      callList: () => bridge.call<LoopListAnswer>('loopList', {}),
      dispatchLoops: (msg) => store.dispatch(msg),
      onSettled: () => setLoopsGapPending(false),
      scheduleRetry: () => setLoopsResyncRetry((n) => n + 1),
      stillNeeded: () => store.getState().loops.needsResync === true,
    });
  }, [bridge, store, loopsNeedResync, loopsGapPending, loopsResyncRetry]);
  // A notification or Mighty Pet selected a pane. A loop row can target its own local or remote detail.
  useEffect(() => {
    if (!selected) return;
    setSelectedLoopId(selected.loopKey ?? null);
    document.querySelector('.sidebar [data-session-id="' + escapeCssAttr(selected.paneId) + '"]')?.scrollIntoView({ block: 'nearest' });
  }, [selected]);
  const modalPanelOpen = usageReportOpen || issuePickerState.open || gitWorkbenchState.open || taskRunnerState.open || agentContextState.open || sharedMemoryState.open || sandboxState.open || comparePicker !== null || compareView !== null;
  const jarvisBlocked = blocked || modalPanelOpen || reviewOpen;
  const jarvis = useJarvisMode(jarvisBlocked, selected);
  const fullscreen = useJarvisWindow(jarvis.active);
  useShortcuts(blocked || modalPanelOpen, jarvis.active);
  // The Mac's menu bar (D9): Workspace › Show usage opens the cumulative Usage Report dashboard.
  useMenu(blocked || modalPanelOpen, openUsageReportFromMenu, jarvis.active);
  if (!hasSnapshot || !hasShell) return <div className="shell-loading" data-testid="loading">{t('launch.preparing')}</div>;
  const width = live ?? savedWidth;
  const header = selectedLoop || selectedRemote || botBoard || dashboard ? undefined : shellHeader;
  const main = selectedLoop ? <LoopDetail key={selectedLoop.id} loop={selectedLoop} />
    : selectedRemote ? <RemoteLoopDetail key={selectedLoopId ?? ''} loop={selectedRemote.loop} group={selectedRemote.group} />
    : botBoard ? <Suspense fallback={null}><LazyBotBoard /></Suspense>
    : dashboard ? <Dashboard model={dashboard} onUsage={openUsage} />
    : !hasWorkspaces ? <Welcome setupNeeded={setupNeeded} />
    : shellLayout ? <Layout layout={shellLayout} />
    : <EmptyPanes />;
  return (
    <MenuHost>
      <div inert={jarvis.active} className={'shell' + (collapsed ? ' collapsed' : '')} data-testid="shell" style={{ gridTemplateColumns: collapsed ? '0 1fr' : `${width}px 1fr` }}>
        <div className="sidebar-column">
          {!collapsed && <Sidebar selectedLoopId={selectedLoop?.id ?? (selectedRemote ? selectedLoopId : null)} botBoard={botBoard} />}
          {!collapsed && <Grip width={width} setLive={setLive} />}
        </div>
        <div className="detail">
          <Banners />
          {header && <WorkspaceHeader header={header} counts={headerCounts} layoutMode={shellLayout?.mode ?? snapshotLayout} />}
          <main className="shell-main">{main}</main>
          <StatusBar usageOpen={usageOpen} setUsageOpen={closeUsage} />
        </div>
      </div>
      {jarvis.dictating && <div role="status" className="jarvis-mode-notice">{t('jarvis.dictating')}</div>}
      {jarvis.active && (
        <div className="jarvis-layer" data-page-overlay="">
          <ErrorBoundary scope="pane">
            <Suspense fallback={<div className="jarvis-loading">{t('launch.preparing')}</div>}>
              <LazyJarvis blocked={jarvisBlocked} onCode={jarvis.navigate} fullscreen={fullscreen} />
            </Suspense>
          </ErrorBoundary>
        </div>
      )}
      {hasNatives && <Suspense fallback={null}><LazySurfaces skipInitialSync /></Suspense>}
      {reviewOpen && <Suspense fallback={null}><LazyReviewPanel /></Suspense>}
      {comparePicker && (
        <Suspense fallback={null}>
          <LazyComparePicker paneId={comparePicker.paneId} text={comparePicker.text} onClose={() => setComparePicker(null)}
            onStarted={(compareId) => { const paneId = comparePicker.paneId; setComparePicker(null); setCompareView({ paneId, compareId }); }} />
        </Suspense>
      )}
      {compareView && <Suspense fallback={null}><LazyComparePanel paneId={compareView.paneId} compareId={compareView.compareId} onClose={() => setCompareView(null)} /></Suspense>}
      {/* MC-71: the new-bot wizard, opened by the 봇 tab's 봇 추가. */}
      <BotWizardHost />
      {/* MC-119: the loop create sheet, opened by the composer's send menu, shortcut, or 루프 tab's + 루프 시작. */}
      <LoopCreateHost />
      {/* MC-73: the bots' report box at the right edge. */}
      <ReportBoxHost />
      <BotMemoryHost />
      {/* MC-144: one bot's home, opened from its row's menu. */}
      <BotHomeHost />
      {usageReportOpen && <Suspense fallback={null}><LazyUsageReportPanel open={usageReportOpen} onClose={() => setUsageReportOpen(false)} /></Suspense>}
      {issuePickerState.open && (
        <Suspense fallback={null}>
          <LazyIssuePickerPanel
            open={issuePickerState.open}
            workspaceId={issuePickerState.workspaceId ?? activeWorkspaceId}
            paneId={issuePickerState.paneId ?? activePaneId}
            initialSettingsOpen={issuePickerState.settingsOpen}
            onClose={() => setIssuePickerState((prev) => ({ ...prev, open: false }))}
            onAttachToComposer={(text) => {
              const targetPane = issuePickerState.paneId ?? activePaneId;
              if (targetPane) store.dispatch({ kind: 'fill', paneId: targetPane, text, append: true });
            }}
          />
        </Suspense>
      )}
      {gitWorkbenchState.open && (
        <Suspense fallback={null}>
          <LazyGitWorkbenchPanel
            open={gitWorkbenchState.open}
            workspaceId={gitWorkbenchState.workspaceId ?? activeWorkspaceId}
            paneId={gitWorkbenchState.paneId}
            initialTab={gitWorkbenchState.tab}
            onClose={() => setGitWorkbenchState((prev) => ({ ...prev, open: false }))}
          />
        </Suspense>
      )}
      {taskRunnerState.open && (
        <Suspense fallback={null}>
          <LazyTaskRunnerPanel
            open={taskRunnerState.open}
            workspaceId={taskRunnerState.workspaceId ?? activeWorkspaceId}
            paneId={taskRunnerState.paneId}
            onClose={() => setTaskRunnerState((prev) => ({ ...prev, open: false }))}
          />
        </Suspense>
      )}
      {agentContextState.open && (
        <Suspense fallback={null}>
          <LazyAgentContextPanel
            key={JSON.stringify([agentContextState.workspaceId ?? activeWorkspaceId, agentContextState.paneId])}
            paneId={agentContextState.paneId}
            initialTab={agentContextState.tab}
            open={agentContextState.open}
            workspaceId={agentContextState.workspaceId ?? activeWorkspaceId}
            onClose={() => setAgentContextState((prev) => ({ ...prev, open: false }))}
          />
        </Suspense>
      )}
      {sharedMemoryState.open && (
        <Suspense fallback={null}>
          <LazySharedMemoryPanel
            open={sharedMemoryState.open}
            initialContent={sharedMemoryState.draft}
            workspaceId={sharedMemoryState.workspaceId ?? activeWorkspaceId}
            onClose={() => setSharedMemoryState((prev) => ({ ...prev, open: false }))}
          />
        </Suspense>
      )}
      {sandboxState.open && (
        <Suspense fallback={null}>
          <LazySandboxPanel open={sandboxState.open} workspaceId={sandboxState.workspaceId ?? activeWorkspaceId}
            onClose={() => setSandboxState((prev) => ({ ...prev, open: false }))} />
        </Suspense>
      )}
      <Dialogs />
      {hasPicture && <Suspense fallback={null}><LazyPictureViewer /></Suspense>}
    </MenuHost>
  );
}
