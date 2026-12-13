// The sidebar (spec section 2; MainWindow.Sidebar.cs, Navigation.cs, Delegation.cs): search, the work-status entry, the
// workspaces with their panes and delegated children, the layout choice and the footer. Every row's words, counts and state
// are the host's (WebShellModel); every click runs a window action.
import { memo, useCallback, useEffect, useMemo, useState } from 'react';
import { QuickBot, openQuickBot } from './QuickBot';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { startVisibleInterval } from '../app/visibility';
import { ProviderMark } from '../conversation/ProviderMark';
import { activeSessionId } from '../store/store';
import { chooseKeyboard } from '../panes/terminal/focus';
import { useAddMenu, useWorkspaceAddChoices } from './addMenu';
import { sidebarGroups } from './servers';
import { nestForks } from './forks';
import { naturalWhen, scheduleWords } from './botTime';
import { botCounts, workspaceItems, botMatches, botKind, botState, groupByKind, groupByState, sidebarTabEvent, statusLine, switchSidebarTab, watchWords, type BotKind, type BotState, type SidebarTab } from './botTab';
import { macHost } from './menu';
import { openBotWizard } from './BotWizard';
import { openBotHome } from './BotHome';
import { openReportBox } from './ReportBox';
import { openBotMemory } from './botMemoryRules';
import { clockOf, statusMarks } from './reportRules';
import { BetaBadge, StatusCounts, StatusGlyph, useCall, useMenu, usePaneInfo, usePaneInfoById, type MenuItem } from './parts';
import type { CardAction, ChildCard, PaneCompare, PaneInfo, RemoteServer, SidebarBot, SidebarItem, SidebarWorkspace } from './types';
import { Icon } from '../icons/Icon';
import { ModeSwitch } from '../jarvis/ModeSwitch';
import appIcon from '../assets/app-icon.png';
import { Pending } from '../pending/Pending';
import { PaneSignals } from '../pane/PaneSignals';
import { waitingPanes } from '../review/waiting';
import { setReviewQueue, toggleReview, useReviewOpen, useReviewQueue, type ReviewQueue } from '../review/queue';
import { LoopTab } from '../loops/LoopTab';
import { closeLoopDetail, openLoopDetail } from '../loops/events';
import { loopCounts, loopMatches, loopOfBotPane } from '../loops/model';
import { useLoopLine, useLoopLines } from '../loops/useLoopLines';

export const sidebarSearchId = 'sidebar-search';

/**
 * 검토: the review queue's entry (review/ReviewPanel.tsx) with what is waiting as its badge. The queue is asked for once as the sidebar
 * mounts (the host reads it the first time); the host's pushes keep the badge up to date.
 */
export const ReviewEntry = memo(function ReviewEntry() {
  const { t, bridge } = useServices();
  const queue = useReviewQueue();
  const open = useReviewOpen();
  useEffect(() => { void bridge.call<ReviewQueue>('reviewQueue').then(setReviewQueue, () => {}); }, [bridge]);
  const waiting = useStoreSelector((state) => waitingPanes(state.shell?.panes).length);
  const count = (queue?.count ?? 0) + waiting;
  return (
    <button type="button" className={'sidebar-entry' + (open ? ' selected' : '')} title={t('review.sidebarHelp')} data-testid="sidebar-review" onClick={toggleReview}>
      <span className="sidebar-entry-tile review-tile" aria-hidden="true"><Icon name="list-checks" size={12} weight={2.6} /></span>
      <span className="sidebar-entry-title">{t('review.sidebar')}</span>
      {count > 0 && <span className="sidebar-review-count" data-testid="sidebar-review-count" aria-label={t('review.summary', { count })}>{count}</span>}
    </button>
  );
});

/** Makes a pane the active one: drawn at once, then the host's SelectLayoutSession saves it. */
export function useChoosePane(): (id: string, method?: 'selectSession' | 'activatePane') => void {
  const { bridge, store } = useServices();
  return useCallback((id: string, method: 'selectSession' | 'activatePane' = 'selectSession') => {
    closeLoopDetail();
    store.dispatch({ kind: 'choose', paneId: id });
    // A choice the host turned down (a dialog was open) is forgotten after a while; one it took is forgotten as its state arrives.
    void bridge.call(method, { id }).catch(() => {}).finally(() => setTimeout(() => { if (store.getState().chosen === id) store.dispatch({ kind: 'choose', paneId: undefined }); }, 1500));
  }, [bridge, store]);
}

function childMenu(call: (method: string, args?: unknown) => void, id: string, actions: readonly CardAction[] | undefined): MenuItem[] {
  return (actions ?? []).map((a) => ({ label: a.label, action: () => call('childAction', { id, action: a.action }) }));
}

const ChildCardLine = memo(function ChildCardLine({ id, card }: { id: string; card: ChildCard }) {
  const { t } = useServices();
  const call = useCall();
  return (
    <div className="child-card" data-testid={'child-card-' + id}>
      {card.busy ? <div className="child-card-busy"><Pending busy showsLabel={false} />{t('delegation.card.working')}</div> : card.actions.length > 0 && (
        <div className="child-card-actions">
          {card.actions.map((a) => (
            <button key={a.action} type="button" className={'child-card-action' + (a.action === 'discard' ? ' quiet' : '')} title={a.help} aria-label={a.help}
              onClick={() => call('childAction', { id, action: a.action })}>{a.label}</button>
          ))}
        </div>
      )}
      {card.held && <div className="child-card-held" title={t('delegation.card.heldNoticesHelp')}>{card.held}</div>}
      {card.note && <div className={'child-card-note tone-text-' + (card.noteTone ?? 'idle')}>{card.note}</div>}
      {card.kept && <div className="child-card-note tone-text-wait">{card.kept}</div>}
    </div>
  );
});

/** MC-29: the words of a compare run's card: how many children, then how many of them run, reported, failed, merged, were discarded. */
export function compareCardWords(card: PaneCompare, t: (key: string, subs?: Readonly<Record<string, string | number>>) => string): { title: string; counts: string } {
  const counts = [
    card.running > 0 ? t('compare.card.running', { count: card.running }) : null,
    card.reported > 0 ? t('compare.card.reported', { count: card.reported }) : null,
    card.failed > 0 ? t('compare.card.failed', { count: card.failed }) : null,
    card.merged > 0 ? t('compare.card.merged', { count: card.merged }) : null,
    card.discarded > 0 ? t('compare.card.discarded', { count: card.discarded }) : null,
  ].filter((part): part is string => part !== null);
  return { title: t('compare.card.title', { count: card.total }), counts: counts.join(' · ') };
}

/** MC-29: a compare run's card under the pane that started it; pressed, the compare view opens. */
const CompareCards = memo(function CompareCards({ paneId, cards }: { paneId: string; cards: readonly PaneCompare[] }) {
  const { t } = useServices();
  return (
    <>
      {cards.map((card) => {
        const words = compareCardWords(card, t);
        return (
          <button key={card.id} type="button" className="compare-card" data-testid={'compare-card-' + card.id} title={card.title + '\n' + t('compare.card.open')}
            onClick={() => window.dispatchEvent(new CustomEvent('mighty:open-compare', { detail: { paneId, compareId: card.id } }))}>
            <Icon name="columns-3" size={11} weight={2.2} />
            <span className="compare-card-title">{words.title}</span>
            <span className="compare-card-counts">{words.counts}</span>
          </button>
        );
      })}
    </>
  );
});

/** A pane's row (SessionIndicator): glyph, title in its weight, beta, meta line, waiting words; a delegated child's state word instead. */
/** The sidebar width (px) under which a row's ports and pull request show as icons alone (MC-26). */
const narrowSidebar = 240;
const sidebarDefaultWidth = 252;

const PaneRow = memo(function PaneRow({ info, active, child }: { info: PaneInfo; active: boolean; child?: Extract<SidebarItem, { type: 'pane' }> }) {
  const { t } = useServices();
  const call = useCall();
  const menu = useMenu();
  const choose = useChoosePane();
  const narrow = useStoreSelector((state) => (state.snapshot?.sidebarWidth ?? sidebarDefaultWidth) < narrowSidebar);
  // MC-141: while the app checks or judges, the pane itself is at rest: its row says the loop goes on.
  const doing = useLoopLine(info.id);
  // MC-207: a loop's own bot: its `@name` shows the loop in the 루프 tab rather than the bot in the 봇 tab.
  const botLoopId = useStoreSelector((state) => (info.bot && state.loops.enabled ? loopOfBotPane(state.loops.loops, info.id)?.id : undefined));
  // MC-28: the source's title as it is now (its saved one when it is closed).
  const forkTitle = useStoreSelector((state) => (info.forkedFrom ? state.shell?.panes.find((p) => p.id === info.forkedFrom?.paneId)?.title : undefined));
  // A mirrored pane carries its host's name; its close closes it on that computer.
  const items: MenuItem[] = [
    ...(info.mirror ? [] : [{ label: t('menu.rename'), action: () => call('renameSession', { id: info.id }) }]),
    // MC-58: a top-level agent pane of this computer may be a bot (bot.rs).
    ...(info.kind === 'claude' && !info.mirror && !child ? [{ label: t('bot.menu.edit'), action: () => call('paneBot', { paneId: info.id }) }] : []),
    { label: t('menu.closePane'), action: () => call('closeSession', { id: info.id }) },
  ];
  if (child?.menu?.length) items.push({ separator: true }, ...childMenu(call, info.id, child.menu));
  return (
    <button type="button" className={'sidebar-pane' + (active ? ' active' : '')} data-session-id={info.id} data-testid="sidebar-pane" aria-current={active ? 'true' : undefined}
      title={(info.help || info.title) + (doing ? '\n' + doing : '') + '\n' + t('tooltip.sidebar.paneRowHint')}
      onClick={() => { choose(info.id); chooseKeyboard(info.id); }} onContextMenu={(event) => menu.atPointer(event, items)}>
      <StatusGlyph tone={doing && info.tone !== 'wait' ? 'run' : info.tone} kind={info.kind} />
      <span className="sidebar-pane-text">
        <span className="sidebar-pane-line">
          <span className={'sidebar-pane-title' + (info.settled ? '' : ' strong')}>{info.title}</span>
          {info.beta && <BetaBadge />}
          {/* MC-58: a bot's handle, the name it is called by. */}
          {/* MC-61, MC-68: a click on it shows the bot in the 봇 tab (and opens the pane, as the row does). */}
          {info.bot && <span className="sidebar-bot-mark" title={t('bot.label', { handle: info.bot }) + '\n' + t(botLoopId ? 'bot.sidebar.showLoop' : 'bot.sidebar.showInList')}
            data-testid="sidebar-bot-mark" data-loop-id={botLoopId}
            onClick={(event) => {
              event.stopPropagation();
              // The loop's report opens in the main area (its bot pane is a click away there); a pane chosen now would close it.
              if (botLoopId) { openLoopDetail(botLoopId, true); return; }
              choose(info.id);
              showBotInList(info.id);
            }}>@{info.bot}</span>}
          {info.worktree && <span className="sidebar-worktree-mark" title={info.worktree} aria-label={info.worktree} data-testid="sidebar-worktree-mark"><Icon name="git-branch" size={11} weight={2.2} /></span>}
          {/* MC-28: a forked pane carries the fork mark; its source is named on the meta line. */}
          {info.forkedFrom && <span className="sidebar-fork-mark" title={t('fork.label', { title: forkTitle ?? info.forkedFrom.title })} aria-label={t('fork.label', { title: forkTitle ?? info.forkedFrom.title })} data-testid="sidebar-fork-mark"><Icon name="git-fork" size={11} weight={2.2} /></span>}
          {/* MC-26: its ports and pull request (icons only when the sidebar is narrow), and the dot of a pane waiting for the user. */}
          <PaneSignals info={info} compact={narrow} interactive={false} />
          {info.attention && <span className="sidebar-attention-dot" title={info.attention.help} aria-label={info.attention.help} data-testid="sidebar-attention" />}
        </span>
        <span className="sidebar-pane-meta">
          {info.agent && <ProviderMark provider={info.agent} size={11} />}
          {info.agent && <span>{info.agentLabel}</span>}
          <span className="sidebar-pane-detail">{info.forkedFrom ? '↳ ' + (forkTitle ?? info.forkedFrom.title) + (info.meta ? ' ' + info.meta : '') : doing || info.meta}</span>
        </span>
      </span>
      {child?.stateWord ? <span className={'sidebar-pane-wait tone-text-' + (child.stateTone ?? 'idle')}>{child.stateWord}</span>
        : info.wait && <span className="sidebar-pane-wait tone-text-wait">{info.wait}</span>}
    </button>
  );
});

/** Subscribes to one pane's PaneInfo so unrelated pane status pushes never re-render sibling sidebar rows or WorkspaceGroup. */
const WorkspacePaneItem = memo(function WorkspacePaneItem({ item, indent, active }: { item: Extract<SidebarItem, { type: 'pane' }>; indent: number; active: boolean }) {
  const info = usePaneInfoById(item.id);
  if (!info) return null;
  return (
    <div className="sidebar-child" style={{ paddingLeft: 22 + (item.depth + indent) * 16 }}>
      <PaneRow info={info} active={active} child={item.depth > 0 ? item : undefined} />
      {item.card && <ChildCardLine id={item.id} card={item.card} />}
      {info.compares && info.compares.length > 0 && <CompareCards paneId={item.id} cards={info.compares} />}
    </div>
  );
});

const WorkspaceGroup = memo(function WorkspaceGroup({ workspace, selected, activeId, bots, dashboard }: { workspace: SidebarWorkspace; selected: boolean; activeId?: string; bots: readonly SidebarBot[]; dashboard: boolean }) {
  const { t } = useServices();
  const call = useCall();
  const menu = useMenu();
  const addMenu = useAddMenu();
  const worktreeMode = useStoreSelector((state) => state.snapshot?.workspaces.find((w) => w.id === workspace.id)?.paneWorktreeMode ?? 'ask');
  const visibleItems = useMemo(() => workspaceItems(workspace.items ?? [], bots), [workspace.items, bots]);
  // Track only fork-parent links for top-level panes in this workspace so unrelated pane updates never re-render WorkspaceGroup.
  const forkLinksKey = useStoreSelector((state) => {
    if (!workspace.expanded || visibleItems.length === 0) return '';
    const panes = state.shell?.panes;
    if (!panes || panes.length === 0) return '';
    let key = '';
    for (const item of visibleItems) {
      if (item.type !== 'pane' || item.depth !== 0) continue;
      const source = panes.find((p) => p.id === item.id)?.forkedFrom?.paneId;
      if (source) key += `${item.id}>${source};`;
    }
    return key;
  });
  const nestedItems = useMemo(() => {
    if (!workspace.expanded) return [];
    if (!forkLinksKey) return visibleItems.map((item) => ({ item, indent: 0 }));
    const forkMap = new Map<string, PaneInfo>();
    for (const entry of forkLinksKey.split(';')) {
      if (!entry) continue;
      const sep = entry.indexOf('>');
      if (sep <= 0) continue;
      const id = entry.slice(0, sep);
      const paneId = entry.slice(sep + 1);
      forkMap.set(id, { id, forkedFrom: { paneId, title: '' } } as PaneInfo);
    }
    return nestForks(visibleItems, forkMap);
  }, [workspace.expanded, visibleItems, forkLinksKey]);
  // A mirror workspace is the host's: named and shared there, it leaves when that computer stops sharing it.
  const items: MenuItem[] = workspace.mirror ? [] : [
    { label: t('menu.rename'), action: () => call('renameWorkspace', { id: workspace.id }) },
    { label: t('workspace.menu.remove'), action: () => call('removeWorkspace', { id: workspace.id }) },
  ];
  if (workspace.local) items.push(
    { label: t('menu.showInExplorer'), action: () => call('showInExplorer', { id: workspace.id }) },
    { separator: true },
    { label: t('menu.showFiles'), action: () => call('openFiles', { workspaceId: workspace.id }) },
    { label: t('workMap.open'), action: () => { closeLoopDetail(); call('openWorkMap', { workspaceId: workspace.id }); } },
    // 대화 검색 is the Rust host's (conversation_search.rs).
    ...(import.meta.env.MODE === 'tauri' ? [
      { label: t('git.workbench.open'), action: () => window.dispatchEvent(new CustomEvent('mighty:open-git-workbench', { detail: { workspaceId: workspace.id, paneId: null } })) },
      { label: t('projectTasks.open'), action: () => window.dispatchEvent(new CustomEvent('mighty:open-tasks', { detail: { workspaceId: workspace.id, paneId: null } })) },
      { label: t('agentContext.open'), action: () => window.dispatchEvent(new CustomEvent('mighty:open-agent-context', { detail: { workspaceId: workspace.id, paneId: null } })) },
      { label: t('sharedMemory.open'), action: () => window.dispatchEvent(new CustomEvent('mighty:open-shared-memory', { detail: { workspaceId: workspace.id, paneId: null } })) },
      { label: t('conversationSearch.open'), action: () => call('openConversationSearch', { workspaceId: workspace.id }) },
      { label: t('integrations.menu.browse'), action: () => window.dispatchEvent(new CustomEvent('mighty:open-issues', { detail: { workspaceId: workspace.id, paneId: null, settingsOpen: false } })) },
      { label: t('integrations.menu.settings'), action: () => window.dispatchEvent(new CustomEvent('mighty:open-issues', { detail: { workspaceId: workspace.id, paneId: null, settingsOpen: true } })) },
      // MC-34: the workspace's sandbox (on the Mac; Windows says it is not supported yet).
      { label: t('sandbox.menu.settings'), action: () => window.dispatchEvent(new CustomEvent('mighty:open-sandbox', { detail: { workspaceId: workspace.id } })) },
    ] : []),
    // Where its agent panes work and what each new worktree gets (MainWindow.PaneWorktree.cs WorkspaceWorktreeAction).
    { separator: true },
    { label: t('paneWorktree.menu.mode'), disabled: true },
    ...(['ask', 'further', 'every'] as const).map((mode) => ({
      label: (worktreeMode === mode ? '✓ ' : '    ') + t('paneWorktree.mode.' + mode),
      action: () => call('workspaceWorktree', { workspaceId: workspace.id, action: 'mode', mode }),
    })),
    { label: t('paneWorktree.menu.setup'), action: () => call('workspaceWorktree', { workspaceId: workspace.id, action: 'setup' }) },
    { label: t('paneWorktree.menu.copy'), action: () => call('workspaceWorktree', { workspaceId: workspace.id, action: 'copy' }) },
    { label: t('paneWorktree.menu.list'), action: () => call('workspaceWorktree', { workspaceId: workspace.id, action: 'list' }) },
    // GitHub #101: every worktree and build cache under the worktree root, to free disk space.
    { label: t('diskCleanup.menu'), action: () => call('diskCleanupOpen') },
  );
  else if (workspace.ssh) items.push(
    { separator: true },
    // MC-33: an SSH machine's files, read through ssh (read-only).
    { label: t('menu.showFiles'), action: () => call('openFiles', { workspaceId: workspace.id }) },
    // MC-47: its history by version, read on the machine.
    { label: t('workMap.open'), action: () => { closeLoopDetail(); call('openWorkMap', { workspaceId: workspace.id }); } },
    // MC-47: its agent panes' worktrees, on the machine.
    { separator: true },
    { label: t('paneWorktree.menu.mode'), disabled: true },
    ...(['ask', 'further', 'every'] as const).map((mode) => ({
      label: (worktreeMode === mode ? '✓ ' : '    ') + t('paneWorktree.mode.' + mode),
      action: () => call('workspaceWorktree', { workspaceId: workspace.id, action: 'mode', mode }),
    })),
    { label: t('paneWorktree.menu.setup'), action: () => call('workspaceWorktree', { workspaceId: workspace.id, action: 'setup' }) },
    { label: t('paneWorktree.menu.copy'), action: () => call('workspaceWorktree', { workspaceId: workspace.id, action: 'copy' }) },
    { label: t('paneWorktree.menu.list'), action: () => call('workspaceWorktree', { workspaceId: workspace.id, action: 'list' }) },
  );
  else if (import.meta.env.MODE === 'tauri') items.push(
    ...(items.length > 0 ? [{ separator: true }] : []),
    { label: t('sharedMemory.open'), action: () => window.dispatchEvent(new CustomEvent('mighty:open-shared-memory', { detail: { workspaceId: workspace.id, paneId: null } })) },
  );
  const disclosure = t(workspace.expanded ? 'workspace.collapseAccessibility' : 'workspace.expandAccessibility', { workspace: workspace.name });
  return (
    <section className={'sidebar-workspace' + (selected ? ' selected' : '')} data-workspace-id={workspace.id} data-testid="sidebar-workspace">
      <div className="sidebar-workspace-row" onContextMenu={(event) => items.length > 0 && menu.atPointer(event, items)}>
        <button type="button" className="sidebar-workspace-select" title={t('tooltip.sidebar.workspaceRow', { path: workspace.path })} onClick={() => { closeLoopDetail(); call('selectWorkspace', { id: workspace.id }); }}>
          <Icon name={workspace.local ? 'folder' : 'monitor'} size={15} weight={1.5} className="sidebar-workspace-icon" />
          <span className="sidebar-workspace-names">
            <span className="sidebar-workspace-name">{workspace.name}</span>
            {workspace.remoteHost && <span className="sidebar-workspace-host">{workspace.remoteHost}</span>}
          </span>
          <StatusCounts counts={workspace.counts} />
        </button>
        <button type="button" className="sidebar-disclosure" aria-label={disclosure} title={disclosure} aria-expanded={workspace.expanded}
          onClick={() => call('toggleDisclosure', { id: workspace.id })}>
          <Icon name={workspace.expanded ? 'chevron-down' : 'chevron-right'} size={11} weight={2.6} />
        </button>
      </div>
      {workspace.expanded && (
        <div className="sidebar-workspace-panes">
          {/* MC-75: its bots at work are the 봇 tab's. */}
          {nestedItems.map(({ item, indent }) => {
            if (item.type === 'parentClosed') return (
              <div key={'closed-' + item.id} className="sidebar-child" style={{ paddingLeft: 22 + item.depth * 16 }}>
                <div className="sidebar-parent-closed" title={item.help} aria-label={item.name} data-testid={'sidebar-parent-closed-' + item.id}>
                  <Icon name="monitor-x" size={12} weight={1.75} className="sidebar-parent-closed-icon" />
                  <span className="sidebar-parent-closed-label">{item.label}</span>
                  {item.branch && <span className="mono sidebar-parent-closed-branch">{item.branch}</span>}
                  <span className="spacer" />
                  <span className="mono sidebar-parent-closed-count">{item.count}</span>
                </div>
              </div>
            );
            if (item.type === 'closedChild') return (
              <div key={item.id} className="sidebar-child" style={{ paddingLeft: 22 + item.depth * 16 }}>
                <div className="sidebar-closed-child" title={item.title + ' — ' + t('tooltip.sidebar.closedChild')} data-testid={'sidebar-child-' + item.id} onContextMenu={(event) => item.menu.length > 0 && menu.atPointer(event, childMenu(call, item.id, item.menu))}>
                  <StatusGlyph tone={item.tone} />
                  <span className="sidebar-pane-title">{item.title}</span>
                  <span className={'sidebar-pane-wait tone-text-' + item.stateTone}>{item.stateWord}</span>
                </div>
                {item.card && <ChildCardLine id={item.id} card={item.card} />}
              </div>
            );
            return (
              <WorkspacePaneItem key={item.id} item={item} indent={indent} active={!dashboard && item.id === activeId} />
            );
          })}
          <button type="button" className="sidebar-add" title={t('workspace.addPaneHelp')} aria-label={t('workspace.addPaneAccessibility', { workspace: workspace.name })}
            data-testid="sidebar-add" onClick={(event) => addMenu(event.currentTarget, { workspaceId: workspace.id })}>
            <Icon name="plus" size={11} weight={2.6} />{t('workspace.addPane')}
          </button>
        </div>
      )}
    </section>
  );
});

/** A server's header over its workspaces (M/RemoteMirrorViews.swift RemoteServerHeader): "원격 · 이름", "주소 · 상태", its dot, connect button and menu. */
const ServerHeader = memo(function ServerHeader({ server }: { server: RemoteServer }) {
  const { t } = useServices();
  const call = useCall();
  const menu = useMenu();
  const items: MenuItem[] = [];
  // MC-33: an SSH machine: its connection test and the SSH settings (where a folder of it is opened).
  if (server.ssh) {
    if (server.known) items.push({ label: t('ssh.menu.test'), icon: <Icon name="refresh-cw" size={12} />, action: () => call('sshMachineTest', { id: server.id }) });
    items.push({ label: t('ssh.menu.settings'), icon: <Icon name="settings" size={12} />, action: () => call('sshSettings') });
  } else if (server.known && server.connected) {
    items.push({ label: t('remote.mirror.disconnect'), icon: <Icon name="circle-x" size={12} />, action: () => call('serverDisconnect', { id: server.id }) });
  }
  if (!server.ssh) items.push({ label: t('remote.mirror.settings'), icon: <Icon name="settings" size={12} />, action: () => call('connectRemote') });
  return (
    <div className="sidebar-server" title={server.help} data-testid={'sidebar-remote-server-' + server.id} aria-label={server.title + (server.state ? ', ' + server.state : '')}>
      <span className={'sidebar-server-dot tone-bg-' + server.tone} aria-hidden="true" />
      <span className="sidebar-server-names">
        <span className="sidebar-server-title">{server.title}</span>
        {server.line && <span className="sidebar-server-line mono">{server.line}</span>}
      </span>
      <span className="sidebar-server-actions">
        {server.known && !server.connected && !server.ssh && (
          <button type="button" className="sidebar-server-connect" title={t('tooltip.sidebar.serverConnect', { server: server.title })}
            aria-label={`${server.title} ${t('remote.mirror.connect')}`} data-testid={'sidebar-remote-server-connect-' + server.id}
            onClick={() => call('serverConnect', { id: server.id })}>
            <Icon name="network" size={11} weight={2} />
            <span>{t('remote.mirror.connect')}</span>
          </button>
        )}
        <button type="button" className="icon-button sidebar-server-menu" title={t('tooltip.sidebar.serverMenu', { server: server.title })} aria-label={server.title} data-testid={'sidebar-remote-server-menu-' + server.id}
          onClick={(event) => menu.under(event.currentTarget, items)}><Icon name="ellipsis" size={13} weight={2.6} /></button>
      </span>
    </div>
  );
});

/** MC-61: the event a workspace pane row's `@name` sends so the 봇 tab shows that bot (its id the detail). */
const showBotEvent = 'mighty:show-bot';
function showBotInList(id: string) {
  window.dispatchEvent(new CustomEvent<string>(showBotEvent, { detail: id }));
}

/** MC-59: the bot groups folded, kept in this window's storage (every one open unless folded). */
const botCategoriesClosedKey = 'mighty.sidebar.botCategoriesClosed';
/** MC-68: how the 봇 tab groups its bots: by kind (MC-88: the default, 독립 봇 over 워크스페이스 봇) or by state. A key of its own, so the
 * new default reaches a window that chose by state before. */
const botGroupingKey = 'mighty.sidebar.botGroupingByKind';

/** MC-68: the title of each state group of the 봇 tab. */
const stateTitles: Record<BotState, string> = {
  needsYou: 'bot.sidebar.state.needsYou',
  working: 'bot.sidebar.state.working',
  idle: 'bot.sidebar.state.idle',
  asleep: 'bot.sidebar.state.asleep',
};

// MC-250: each kind's group key (kept from MC-88 for the folded groups people already have), title and row mark.
const kindKeys: Record<BotKind, string> = { independent: 'other', workspace: 'workspace', loop: 'loop' };
const kindLabels: Record<BotKind, string> = { independent: 'bot.sidebar.otherBots', workspace: 'bot.sidebar.workspaceBots', loop: 'bot.sidebar.loopBots' };
const kindIcons: Record<BotKind, 'bot' | 'folder' | 'refresh-cw'> = { independent: 'bot', workspace: 'folder', loop: 'refresh-cw' };

function stored<T extends string>(key: string, fallback: T, values: readonly T[]): T {
  try { const value = window.localStorage.getItem(key); return values.includes(value as T) ? value as T : fallback; } catch { return fallback; }
}

/**
 * MC-68: the 봇 tab: every bot (MC-89), grouped by kind (MC-88: 독립 봇 over 워크스페이스 봇) or by state (needs you, working, idle, asleep),
 * each row its name, where it works and one line saying what it is doing; a click selects its pane, a double click its workspace, the
 * row's menu opens its settings or puts it to sleep. `focus` is a bot a pane row's `@name` asked for: brought into view and flashed.
 */
const EMPTY_BOTS: readonly SidebarBot[] = [];
const EMPTY_WORKSPACES: readonly SidebarWorkspace[] = [];

function localDayKey(): string {
  const now = new Date();
  return `${now.getFullYear()}-${now.getMonth()}-${now.getDate()}`;
}

const BotRow = memo(function BotRow({
  bot,
  info,
  doing,
  kind,
  active,
  flashed,
  dayKey: _dayKey,
  onCopyBot,
  onExportRecipe,
  onShowWorkspace,
}: {
  bot: SidebarBot;
  info: PaneInfo | undefined;
  doing: string | undefined;
  kind: BotKind;
  active: boolean;
  flashed: boolean;
  /** Calendar date key so naturalWhen ("tomorrow HH:MM") refreshes after midnight. */
  dayKey: string;
  onCopyBot: (paneId: string) => void;
  onExportRecipe: (paneId: string) => void;
  onShowWorkspace: (id: string | undefined) => void;
}) {
  const { t } = useServices();
  const call = useCall();
  const menu = useMenu();
  const choose = useChoosePane();
  // MC-108: the workspace a double click selects: a workspace bot's, else the first an independent bot watches.
  const home = bot.workspaceId ?? bot.watches?.find((w) => w.workspaceId)?.workspaceId;
  const watching = watchWords(bot);
  const items: MenuItem[] = [
    // MC-144: what it waits for, what comes next, its last runs.
    { label: t('bot.quick.title'), action: () => openQuickBot(bot.id) },
    { label: t('botHome.menu'), action: () => openBotHome(bot.id) },
    { label: t('bot.menu.edit'), action: () => call('paneBot', { paneId: bot.id }) },
    // MC-184: its notes, the shared USER.md, the tidy and the search.
    { label: t('bot.memory.menu'), action: () => openBotMemory(bot.id) },
    // MC-177: duplicate this bot or export as a shareable `.mightybot.json` recipe.
    { label: t('bot.menu.copy'), action: () => onCopyBot(bot.id) },
    { label: t('bot.menu.exportRecipe'), action: () => onExportRecipe(bot.id) },
    // MC-64: 재우기 / 깨우기.
    { label: t(bot.asleep ? 'bot.menu.wake' : 'bot.menu.sleep'), action: () => call('botSleep', { paneId: bot.id, asleep: !bot.asleep }) },
    ...(home ? [{ label: t('bot.menu.showWorkspace'), action: () => onShowWorkspace(home) }] : []),
    // MC-108: a workspace bot made an independent one, working on in its workspace's folder.
    ...(bot.workspaceId ? [{ label: t('bot.menu.makeIndependent'), action: () => call('botMakeIndependent', { paneId: bot.id }) }] : []),
    // MC-73: its reports in the report box.
    { label: t('bot.report.menu'), action: () => openReportBox(bot.handle) },
    { label: t('menu.closePane'), action: () => call('closeSession', { id: bot.id }) },
  ];
  const next = naturalWhen(bot.nextRun, t);
  const cadence = bot.nextWhen ? scheduleWords(bot.nextWhen, t) : '';
  const state = botState(bot, info);
  // MC-73: a bot at rest shows its last report instead (its mark, its time, its summary).
  const report = bot.report && (state === 'idle' || state === 'asleep') ? bot.report : undefined;
  const idleNextLine = cadence && next ? `${cadence} · ${t('bot.sidebar.nextRun', { at: next })}` : statusLine(bot, info, next, t);
  const line = doing && state !== 'needsYou' ? doing : report ? `${statusMarks[report.status]} ${clockOf(report.at)} ${report.summary}` : state === 'idle' ? idleNextLine : statusLine(bot, info, next, t);
  // MC-183: what it waits for, named in the hover.
  const waitingFor = state === 'needsYou' ? info?.attention?.help || info?.attention?.text || info?.wait : undefined;
  const waitingLine = waitingFor && waitingFor !== line ? '\n' + t('bot.sidebar.waitingFor', { what: waitingFor }) : '';
  const jobsLine = bot.jobs ? '\n' + [t('bot.sidebar.jobs', { count: String(bot.jobs) }), cadence, next ? t('bot.sidebar.nextRun', { at: next }) : ''].filter(Boolean).join(' · ') : '';
  return (
    <div className="sidebar-bot-row-wrap" onContextMenu={(event) => menu.atPointer(event, items)}>
      <button type="button" className={'sidebar-pane sidebar-bot state-' + state + (active ? ' active' : '') + (flashed ? ' flashed' : '') + (bot.asleep ? ' asleep' : '')} data-testid="sidebar-bot" data-session-id={bot.id}
        title={t('bot.label', { handle: bot.handle }) + '\n' + line + waitingLine + jobsLine + (watching ? '\n' + t('bot.sidebar.watches', { what: watching }) : '') + (bot.folder ? '\n' + bot.folder : '') + (home ? '\n' + t('bot.sidebar.doubleClick') : '')}
        onClick={() => choose(bot.id)} onDoubleClick={() => onShowWorkspace(home)}>
        <StatusGlyph tone={doing && info?.tone !== 'wait' ? 'run' : info?.tone ?? 'idle'} kind={info?.kind ?? 'claude'} />
        <span className="sidebar-pane-text">
          <span className="sidebar-pane-line">
            {/* MC-88: what kind of bot it is, at a glance: a folder for a workspace bot, the bot for an independent one, (MC-250) the loop's mark for a 루프봇. */}
            <span className={'sidebar-bot-kind ' + kind} data-testid="sidebar-bot-kind" title={t(kindLabels[kind])} aria-label={t(kindLabels[kind])}>
              <Icon name={kindIcons[kind]} size={11} weight={2} />
            </span>
            <span className={'sidebar-pane-title' + (info?.settled === false ? ' strong' : '')}>@{bot.handle}</span>
            {/* MC-61: a workspace bot's workspace after its name. */}
            {bot.workspaceId && bot.workspace && <span className="sidebar-bot-workspace" data-testid="sidebar-bot-workspace">{bot.workspace}</span>}
            {/* MC-108: what an independent bot watches (a workspace or a GitHub repository; more in the tooltip). */}
            {!bot.workspaceId && bot.watches?.[0] && (
              <span className={'sidebar-bot-workspace sidebar-bot-watch ' + bot.watches[0].kind} data-testid="sidebar-bot-watch" title={t('bot.sidebar.watches', { what: watching })}>
                <Icon name={bot.watches[0].kind === 'repo' ? 'git-branch' : 'folder'} size={10} weight={2} />
                <span className="sidebar-bot-watch-label">{bot.watches[0].label}</span>{bot.watches.length > 1 && <span>+{bot.watches.length - 1}</span>}
              </span>
            )}
            {/* MC-64: asleep, or the next scheduled run (when the line says something else). */}
            {bot.asleep && <span className="sidebar-bot-sleep" aria-label={t('bot.sidebar.asleep')} data-testid="sidebar-bot-asleep">💤</span>}
            {!bot.asleep && next && state !== 'idle' && <span className="sidebar-bot-next" data-testid="sidebar-bot-next">⏰ {next}</span>}
            {state === 'needsYou' && <span className="sidebar-attention-dot" title={info?.attention?.help ?? line} aria-label={info?.attention?.help ?? line} />}
            {bot.report?.unread && state !== 'needsYou' && <span className="sidebar-report-unread" title={t('bot.report.unread')} aria-label={t('bot.report.unread')} />}
          </span>
          {/* MC-68: what it is doing, in one line. */}
          <span className="sidebar-pane-meta">
            {info?.agent && <ProviderMark provider={info.agent} size={11} />}
            <span className={'sidebar-pane-detail sidebar-bot-line' + (state === 'needsYou' ? ' tone-text-wait' : '')} data-testid="sidebar-bot-line">{line}</span>
          </span>
        </span>
      </button>
      {/* MC-176: quick shortcut from the sidebar bot row to the bot home panel. */}
      <button type="button" className="icon-button sidebar-bot-home-btn" data-testid="sidebar-bot-home"
        title={t('botHome.menu')} aria-label={t('botHome.menu')} onClick={() => openBotHome(bot.id)}>
        <Icon name="sliders-horizontal" size={12} />
      </button>
    </div>
  );
});

const BotTab = memo(function BotTab({ bots, activeId, search, workspaces, focus, onFocused }: {
  bots: readonly SidebarBot[]; activeId: string | undefined; search: string; workspaces: readonly SidebarWorkspace[];
  focus: string | undefined; onFocused: () => void;
}) {
  const { t, bridge } = useServices();
  const panes = usePaneInfo();
  const call = useCall();
  const menu = useMenu();
  const choose = useChoosePane();
  const [recipeDropping, setRecipeDropping] = useState(false);
  const [recipeNote, setRecipeNote] = useState<string | null>(null);
  // Refresh naturalWhen ("tomorrow HH:MM") across midnight without re-rendering during the day.
  const [dayKey, setDayKey] = useState(localDayKey);
  useEffect(
    () => startVisibleInterval(60_000, () => setDayKey((prev) => {
      const next = localDayKey();
      return next === prev ? prev : next;
    }), { immediate: false, runOnResume: true }),
    [],
  );
  const copyBot = useCallback((paneId: string) => {
    void bridge.call<{ paneId?: string; handle?: string; error?: string }>('botCopy', { paneId }).then((answer) => {
      if (answer?.error) { setRecipeNote(answer.error); return; }
      if (answer?.paneId) {
        choose(answer.paneId);
        window.dispatchEvent(new CustomEvent<string>('mighty:show-bot', { detail: answer.paneId }));
      }
    }, () => setRecipeNote(t('bot.wizard.notMade')));
  }, [bridge, choose, t]);
  const exportRecipe = useCallback((paneId: string) => {
    void bridge.call<{ ok?: boolean; note?: string; error?: string; cancelled?: boolean }>('botExportRecipe', { paneId }).then((answer) => {
      if (answer?.cancelled) return;
      if (answer?.error || answer?.note) setRecipeNote(answer.error ?? answer.note ?? null);
    }, () => setRecipeNote(t('bot.recipe.exportFailed')));
  }, [bridge, t]);
  const importRecipeFile = useCallback(() => {
    void bridge.call<{ ok?: boolean; error?: string; cancelled?: boolean }>('botImportRecipeFile').then((answer) => {
      if (answer?.cancelled) return;
      if (answer?.error) setRecipeNote(answer.error);
    }, () => setRecipeNote(t('bot.recipe.importFailed')));
  }, [bridge, t]);
  const importRecipeDrop = async (file: File) => {
    if (file.size > 64 * 1024) {
      setRecipeNote(t('bot.recipe.tooLarge', { kb: 64 }));
      return;
    }
    try {
      const text = await file.text();
      const answer = await bridge.call<{ ok?: boolean; error?: string }>('botImportRecipeText', { text, filename: file.name });
      if (answer?.error) setRecipeNote(answer.error);
    } catch {
      setRecipeNote(t('bot.recipe.importFailed'));
    }
  };
  useEffect(() => {
    if (!recipeNote) return;
    const timer = window.setTimeout(() => setRecipeNote(null), 5000);
    return () => window.clearTimeout(timer);
  }, [recipeNote]);
  const reportsUnread = useStoreSelector((state) => state.shell?.botReportsUnread ?? 0);
  const paused = useStoreSelector((state) => state.shell?.automationPaused ?? false);
  // MC-250: the panes of the bots loops made for themselves, the 루프봇 group (joined, so an unrelated loop change draws nothing).
  const loopBotKey = useStoreSelector((state) => state.loops.loops.filter((loop) => loop.bot).map((loop) => loop.paneId).sort().join('\n'));
  const loopBots = useMemo(() => new Set(loopBotKey ? loopBotKey.split('\n') : []), [loopBotKey]);
  const [grouping, setGroupingState] = useState<'state' | 'kind'>(() => stored(botGroupingKey, 'kind', ['state', 'kind'] as const));
  const setGrouping = (next: 'state' | 'kind') => {
    setGroupingState(next);
    try { window.localStorage.setItem(botGroupingKey, next); } catch { /* storage off: this session only */ }
  };
  const [closed, setClosed] = useState<string[]>(() => {
    try { return JSON.parse(window.localStorage.getItem(botCategoriesClosedKey) ?? '[]') as string[]; } catch { return []; }
  });
  const toggleGroup = (key: string) => {
    const next = closed.includes(key) ? closed.filter((k) => k !== key) : [...closed, key];
    setClosed(next);
    try { window.localStorage.setItem(botCategoriesClosedKey, JSON.stringify(next)); } catch { /* storage off: this session only */ }
  };
  const showWorkspace = useCallback((id: string | undefined) => {
    if (!id) return;
    switchSidebarTab('workspaces');
    call('selectWorkspace', { id });
    if (workspaces.some((w) => w.id === id && !w.expanded)) call('toggleDisclosure', { id });
    // Once the list has drawn the workspace's open group, its row is brought into view.
    window.requestAnimationFrame(() => document.querySelector(`[data-workspace-id="${CSS.escape(id)}"]`)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }));
  }, [call, workspaces]);
  // MC-89: every bot is listed; the tab has no "at work only" view.
  const shown = useMemo(() => bots.filter((bot) => botMatches(bot, panes.get(bot.id), search)), [bots, panes, search]);
  const groups: { key: string; label: string; bots: SidebarBot[] }[] = useMemo(() => (grouping === 'state'
    ? groupByState(shown, panes).map((group) => ({ key: 'state:' + group.state, label: stateTitles[group.state], bots: group.bots }))
    : groupByKind(shown, panes, loopBots).map((group) => ({ key: kindKeys[group.kind], label: kindLabels[group.kind], bots: group.bots }))), [grouping, shown, panes, loopBots]);
  // MC-61: a pane row's `@name` asks for its bot: shown, its group opened, the row brought into view and flashed.
  const [flashed, setFlashed] = useState<string | undefined>();
  useEffect(() => {
    if (!focus) return;
    const bot = bots.find((b) => b.id === focus);
    onFocused();
    if (!bot) return;
    const state = botState(bot, panes.get(bot.id));
    const key = grouping === 'state' ? 'state:' + state : kindKeys[botKind(bot, loopBots)];
    if (closed.includes(key)) toggleGroup(key);
    setFlashed(focus);
    window.requestAnimationFrame(() => document.querySelector(`[data-testid="sidebar-bot"][data-session-id="${CSS.escape(focus)}"]`)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }));
  });
  useEffect(() => {
    if (!flashed) return;
    const timer = window.setTimeout(() => setFlashed(undefined), 1600);
    return () => window.clearTimeout(timer);
  }, [flashed]);
  const loopLine = useLoopLines();
  const options: MenuItem[] = [
    { label: (grouping === 'kind' ? '✓ ' : '    ') + t('bot.sidebar.groupByKind'), action: () => setGrouping('kind') },
    { label: (grouping === 'state' ? '✓ ' : '    ') + t('bot.sidebar.groupByState'), action: () => setGrouping('state') },
    { separator: true },
    // MC-177: import a `.mightybot.json` recipe (always goes through the approval sheet).
    { label: t('bot.recipe.import'), action: importRecipeFile },
    { separator: true },
    // MC-144: 모두 멈춤.
    ...(paused
      ? [{ label: t('automation.paused.resume'), action: () => call('botsPause', { on: false }) }]
      : [
        { label: t('automation.paused.pause'), action: () => call('botsPause', { on: true }) },
        { label: t('automation.paused.pauseAndStop'), action: () => call('botsPause', { on: true, stop: true }) },
      ]),
  ];
  return (
    <div
      className={'sidebar-bots' + (recipeDropping ? ' recipe-dropping' : '')}
      role="tabpanel"
      data-testid="sidebar-bots"
      onDragOver={(event) => {
        if ((event.target as Element).closest('[data-testid="sidebar-bot"]') && event.dataTransfer.types.includes('text/uri-list')) event.preventDefault();
        if (event.dataTransfer.types.includes('Files')) {
          event.preventDefault();
          setRecipeDropping(true);
        }
      }}
      onDragLeave={() => setRecipeDropping(false)}
      onDrop={(event) => {
        setRecipeDropping(false);
        const file = event.dataTransfer.files?.[0];
        const target = (event.target as Element).closest<HTMLElement>('[data-testid="sidebar-bot"]')?.dataset.sessionId;
        const url = event.dataTransfer.getData('text/uri-list').split(/\r?\n/).find(s => /^https?:\/\//i.test(s));
        if (target && (file || url) && !file?.name.endsWith('.mightybot.json')) {
          event.preventDefault();
          event.stopPropagation();
          openQuickBot(target, Array.from(event.dataTransfer.files), file ? '' : url, event.isTrusted);
          return;
        }
        if (!file) return;
        event.preventDefault();
        void importRecipeDrop(file);
      }}
    >
      {/* MC-71: 봇 추가 opens the new-bot wizard, the list's first row. */}
      <button type="button" className="sidebar-list-add" title={t('bot.sidebar.add')} data-testid="sidebar-add-bot" onClick={openBotWizard}>
        <Icon name="plus" size={13} />{t('bot.sidebar.add')}
      </button>
      {recipeNote && (
        <div className="sidebar-paused" role="status" data-testid="sidebar-recipe-note">
          <span>{recipeNote}</span>
        </div>
      )}
      {paused && (
        <div className="sidebar-paused" role="status" data-testid="sidebar-bots-paused">
          <span className="tone-dot dot-wait" aria-hidden="true" />
          <span>{t('automation.paused.banner')}</span>
          <button type="button" className="btn" data-testid="sidebar-bots-resume" onClick={() => call('botsPause', { on: false })}>{t('automation.paused.resume')}</button>
        </div>
      )}
      <div className="sidebar-section sidebar-bots-header">
        <span className="sidebar-section-title">{t('bot.sidebar.allPanesTitle')}</span>
        <span className="sidebar-section-count">{shown.length}</span>
        <span className="spacer" />
        {/* MC-73: the report box, with how many reports wait unread. */}
        <button type="button" className="sidebar-report-button" title={t('bot.report.title')} data-testid="sidebar-reports" onClick={() => openReportBox()}>
          <Icon name="list-checks" size={11} />{t('bot.report.button')}
          {reportsUnread > 0 && <span className="report-box-count">{reportsUnread}</span>}
        </button>
        <button type="button" className="icon-button" title={t('bot.sidebar.options')} aria-label={t('bot.sidebar.options')} data-testid="sidebar-bot-options"
          onClick={(event) => menu.under(event.currentTarget, options)}>
          <Icon name="ellipsis" size={13} weight={2.6} />
        </button>
      </div>
      {groups.map((group) => {
        const folded = closed.includes(group.key);
        return (
          <div key={group.key} className="sidebar-bot-category" data-testid={'sidebar-bot-category-' + group.key}>
            <button type="button" className="sidebar-bot-category-header" aria-expanded={!folded} title={t(folded ? 'bot.sidebar.expand' : 'bot.sidebar.collapse')}
              onClick={() => toggleGroup(group.key)}>
              <Icon name={folded ? 'chevron-right' : 'chevron-down'} size={10} weight={2.6} />
              <span className="sidebar-bot-category-title">{t(group.label)}</span>
              <span className="sidebar-section-count">{group.bots.length}</span>
            </button>
            {!folded && (
              <div className="sidebar-bot-category-rows">
                {group.bots.map((bot) => (
                  <BotRow
                    key={bot.id}
                    bot={bot}
                    info={panes.get(bot.id)}
                    doing={loopLine(bot.id)}
                    kind={botKind(bot, loopBots)}
                    active={bot.id === activeId}
                    flashed={bot.id === flashed}
                    dayKey={dayKey}
                    onCopyBot={copyBot}
                    onExportRecipe={exportRecipe}
                    onShowWorkspace={showWorkspace}
                  />
                ))}
              </div>
            )}
          </div>
        );
      })}
      {shown.length === 0 && search.trim().length === 0 && (
        <div className="sidebar-bots-empty" data-testid="sidebar-bots-empty">
          <span>{t('bot.sidebar.empty')}</span>
          <button type="button" className="sidebar-open-folder" onClick={openBotWizard}><Icon name="plus" size={14} />{t('bot.sidebar.add')}</button>
        </div>
      )}
    </div>
  );
});

/** MC-68 / MC-119 / MC-228: the sidebar's tabs, 워크스페이스, (when botsEnabled) 봇, and (when loopsEnabled) 루프. */
const SidebarTabs = memo(function SidebarTabs({ tab, onTab, workspaceCount, botsEnabled, botCount, needsYou, working, loopsEnabled, loopCount, loopsWaiting, loopsRunning }: {
  tab: SidebarTab; onTab: (tab: SidebarTab) => void; workspaceCount: number; botsEnabled: boolean; botCount: number; needsYou: number; working: number;
  loopsEnabled: boolean; loopCount: number; loopsWaiting: number; loopsRunning: number;
}) {
  const { t } = useServices();
  const mac = import.meta.env.MODE === 'tauri' && macHost();
  const key = (n: number) => (mac ? '⌘' : 'Ctrl+') + n;
  const tabCount = 1 + (botsEnabled ? 1 : 0) + (loopsEnabled ? 1 : 0);
  if (tabCount <= 1) return null;
  return (
    <div className="sidebar-tabs" data-testid="sidebar-tabs">
      <div className={'sidebar-tabs-track' + (tabCount >= 3 ? ' three' : '')} role="tablist" aria-label={t('sidebar.tabs')}>
        <button type="button" role="tab" aria-selected={tab === 'workspaces'} className={tab === 'workspaces' ? 'on' : ''} data-testid="sidebar-tab-workspaces"
          title={t('sidebar.tab.workspacesHelp', { key: key(1) })} onClick={() => onTab('workspaces')}>
          <Icon name="folder" size={13} weight={2} className="sidebar-tab-icon" />
          <span className="sidebar-tab-label">{t('sidebar.workspacesHeader')}</span>
          <span className="sidebar-tab-count" title={t('tooltip.sidebar.workspaceCount', { count: workspaceCount })}>{workspaceCount}</span>
        </button>
        {botsEnabled && (
          <button type="button" role="tab" aria-selected={tab === 'bots'} className={tab === 'bots' ? 'on' : ''} data-testid="sidebar-tab-bots"
            title={t('sidebar.tab.botsHelp', { key: key(2) }) + (needsYou > 0 ? '\n' + t('sidebar.tab.botsNeedYou', { count: needsYou }) : '') + (working > 0 ? '\n' + t('sidebar.tab.botsWorking', { count: working }) : '')}
            onClick={() => onTab('bots')}>
            {/* MC-86: a bot at work turns the tab's mark into the running glyph the panes use. */}
            {working > 0
              ? <span className="sidebar-tab-icon" data-testid="sidebar-tab-bots-working" aria-label={t('sidebar.tab.botsWorking', { count: working })}><StatusGlyph tone="run" size={13} /></span>
              : <Icon name="bot" size={13} weight={2} className="sidebar-tab-icon" />}
            <span className="sidebar-tab-label">{t('bot.sidebar.title')}</span>
            <BetaBadge />
            {needsYou > 0
              ? <span className="sidebar-tab-badge" data-testid="sidebar-tab-bots-badge" aria-label={t('sidebar.tab.botsNeedYou', { count: needsYou })}>{needsYou}</span>
              : <span className={'sidebar-tab-count' + (working > 0 ? ' working' : '')}>{botCount}</span>}
          </button>
        )}
        {loopsEnabled && (
          <button type="button" role="tab" aria-selected={tab === 'loops'} className={tab === 'loops' ? 'on' : ''} data-testid="sidebar-tab-loops"
            title={t('loop.ui.tabHelp', { key: key(3) }) + (loopsWaiting > 0 ? '\n' + t('loop.ui.tabWaiting', { count: loopsWaiting }) : '') + (loopsRunning > 0 ? '\n' + t('loop.ui.tabRunning', { count: loopsRunning }) : '')}
            onClick={() => onTab('loops')}>
            {loopsRunning > 0
              ? <span className="sidebar-tab-icon" data-testid="sidebar-tab-loops-running" aria-label={t('loop.ui.tabRunning', { count: loopsRunning })}><StatusGlyph tone="run" size={13} /></span>
              : <Icon name="refresh-cw" size={13} weight={2} className="sidebar-tab-icon" />}
            <span className="sidebar-tab-label">{t('loop.ui.tab')}</span>
            {loopsWaiting > 0
              ? <span className="sidebar-tab-badge" data-testid="sidebar-tab-loops-badge" aria-label={t('loop.ui.tabWaiting', { count: loopsWaiting })}>{loopsWaiting}</span>
              : <span className={'sidebar-tab-count' + (loopsRunning > 0 ? ' working' : '')}>{loopCount}</span>}
          </button>
        )}
      </div>
    </div>
  );
});

export const Sidebar = memo(function Sidebar({ selectedLoopId = null }: { selectedLoopId?: string | null }) {
  const { t } = useServices();
  const {
    hasSnapshot, hasShell, activeWorkspaceId, theme, activeId, botsEnabled, loopsEnabled,
    dashboard, workspaces, servers, entryCounts, bots, version,
  } = useStoreSelector(
    (state) => ({
      hasSnapshot: state.snapshot !== null,
      hasShell: state.shell !== null,
      activeWorkspaceId: state.snapshot?.activeWorkspaceId,
      theme: state.snapshot?.theme,
      activeId: activeSessionId(state),
      botsEnabled: state.snapshot?.botsEnabled !== false,
      loopsEnabled: state.loops.enabled,
      dashboard: state.shell?.dashboard !== undefined,
      workspaces: state.shell?.workspaces ?? EMPTY_WORKSPACES,
      servers: state.shell?.servers,
      entryCounts: state.shell?.entry,
      bots: state.shell?.bots ?? EMPTY_BOTS,
      version: state.shell?.version ?? '',
    }),
    shallowEqual,
  );
  // Select only aggregate tab badges so individual pane or loop updates that keep counts unchanged skip Sidebar re-renders.
  const counts = useStoreSelector(
    (state) => {
      const botList = state.shell?.bots;
      if (!botList || botList.length === 0) return { needsYou: 0, working: 0 };
      const paneMap = new Map((state.shell?.panes ?? []).map((p) => [p.id, p]));
      const c = botCounts(botList, paneMap);
      return { needsYou: c.needsYou, working: c.working };
    },
    shallowEqual,
  );
  const lCounts = useStoreSelector(
    (state) => {
      if (!state.loops.enabled || state.loops.loops.length === 0) return { total: 0, completed: 0, waiting: 0, running: 0 };
      return loopCounts(state.loops.loops);
    },
    shallowEqual,
  );
  const call = useCall();
  const menu = useMenu();
  const addChoices = useWorkspaceAddChoices();
  const [search, setSearch] = useState('');
  // MC-68: the tab shown (kept in this window's storage), and a bot a pane row's `@name` asked the 봇 tab to show.
  // MC-100: the app opens on the 워크스페이스 tab every time; the tab chosen stays for this run only.
  const [tab, setTab] = useState<SidebarTab>('workspaces');
  const [focusBot, setFocusBot] = useState<string | undefined>();
  const chooseTab = useCallback((next: SidebarTab) => setTab(next), []);
  const clearFocusBot = useCallback(() => setFocusBot(undefined), []);
  useEffect(() => {
    if (!loopsEnabled && tab === 'loops') setTab('workspaces');
    if (!botsEnabled && tab === 'bots') setTab('workspaces');
  }, [botsEnabled, loopsEnabled, tab]);
  useEffect(() => {
    const onTab = (event: Event) => {
      const next = (event as CustomEvent<SidebarTab>).detail;
      if (next === 'loops' && !loopsEnabled) return;
      if (next === 'bots' && !botsEnabled) return;
      chooseTab(next);
    };
    const onShow = (event: Event) => {
      if (!botsEnabled) return;
      chooseTab('bots');
      setFocusBot((event as CustomEvent<string>).detail);
    };
    window.addEventListener(sidebarTabEvent, onTab);
    window.addEventListener(showBotEvent, onShow);
    return () => { window.removeEventListener(sidebarTabEvent, onTab); window.removeEventListener(showBotEvent, onShow); };
  }, [botsEnabled, chooseTab, loopsEnabled]);
  const searching = search.trim().length > 0;
  const rawBotMatchCount = useStoreSelector(
    (state) => {
      if (!searching || !state.shell?.bots?.length) return 0;
      const paneMap = new Map((state.shell.panes ?? []).map((p) => [p.id, p]));
      return state.shell.bots.filter((bot) => botMatches(bot, paneMap.get(bot.id), search)).length;
    },
    Object.is,
    !searching,
  );
  const rawLoopMatchCount = useStoreSelector(
    (state) => (searching && state.loops.enabled ? state.loops.loops.filter((loop) => loopMatches(loop, search)).length : 0),
    Object.is,
    !searching,
  );
  const botMatchCount = searching ? rawBotMatchCount : 0;
  const loopMatchCount = searching ? rawLoopMatchCount : 0;
  const groups = useMemo(() => sidebarGroups(workspaces, servers, search), [workspaces, servers, search]);
  if (!hasSnapshot || !hasShell || !entryCounts) return <nav className="sidebar" />;
  const listed = groups.local;
  // MC-68: what the search finds in the tab not shown.
  const workspaceMatches = listed.length + groups.servers.reduce((n, g) => n + g.workspaces.length, 0);
  return (
    <nav className="sidebar" aria-label={t('sidebar.workspacesHeader')} data-testid="sidebar">
      <ModeSwitch />
      <div className="sidebar-search">
        <Icon name="search" size={14} weight={2} />
        <input id={sidebarSearchId} type="search" placeholder={t('sidebar.searchPlaceholder')} aria-label={t('sidebar.searchPlaceholder')} title={t('tooltip.sidebar.search')} value={search}
          onChange={(event) => setSearch(event.target.value)} />
      </div>
      <button type="button" className={'sidebar-entry' + (dashboard ? ' selected' : '')} title={t('dashboard.sidebarHelp')} data-testid="sidebar-dashboard"
        onClick={() => { closeLoopDetail(); call(dashboard ? 'hideDashboard' : 'showDashboard'); }}>
        <span className="sidebar-entry-tile" aria-hidden="true"><Icon name="layout-grid" size={12} weight={2.6} fill /></span>
        <span className="sidebar-entry-title">{t('phone.dashboard.title')}</span>
        <StatusCounts counts={entryCounts} />
      </button>
      <ReviewEntry />
      <SidebarTabs
        tab={tab}
        onTab={chooseTab}
        workspaceCount={groups.ownCount}
        botsEnabled={botsEnabled}
        botCount={bots.length}
        needsYou={counts.needsYou}
        working={counts.working}
        loopsEnabled={loopsEnabled}
        // MC-249: the completed ones are put away: the tab counts the others.
        loopCount={lCounts.total - lCounts.completed}
        loopsWaiting={lCounts.waiting}
        loopsRunning={lCounts.running}
      />
      <div className="sidebar-list">
        {/* MC-68 / MC-119: the search's finds in the other tabs, one click away. */}
        {tab !== 'workspaces' && searching && workspaceMatches > 0 && (
          <button type="button" className="sidebar-search-elsewhere" data-testid="sidebar-search-in-workspaces" onClick={() => chooseTab('workspaces')}>{t('sidebar.search.inWorkspaces', { count: workspaceMatches })}</button>
        )}
        {botsEnabled && tab !== 'bots' && botMatchCount > 0 && (
          <button type="button" className="sidebar-search-elsewhere" data-testid="sidebar-search-in-bots" onClick={() => chooseTab('bots')}>{t('sidebar.search.inBots', { count: botMatchCount })}</button>
        )}
        {loopsEnabled && tab !== 'loops' && loopMatchCount > 0 && (
          <button type="button" className="sidebar-search-elsewhere" data-testid="sidebar-search-in-loops" onClick={() => chooseTab('loops')}>{t('loop.ui.searchInLoops', { count: loopMatchCount })}</button>
        )}
        {tab === 'workspaces' ? (
          <div className="sidebar-workspaces" role="tabpanel">
            {/* MC-71: the three ways to add a workspace, as the Mac's sidebar menu offers them (M/WorkspaceView.swift:132), the list's first row. */}
            <button type="button" className="sidebar-list-add" title={t('tooltip.sidebar.addWorkspace')} data-testid="sidebar-add-workspace"
              onClick={(event) => menu.under(event.currentTarget, addChoices.map((choice) => ({ label: choice.label, icon: <Icon name={choice.icon} size={12} />, action: choice.run, testId: 'workspace-add-' + choice.key })))}>
              <Icon name="folder-plus" size={13} />{t('workspace.add.menu')}
            </button>
            {listed.length === 0 && groups.servers.every((g) => g.workspaces.length === 0) && (
              <div className="sidebar-empty">{t(searching ? 'sidebar.noSearchResults' : 'dashboard.empty')}</div>
            )}
            {listed.map((workspace) => (
              <WorkspaceGroup key={workspace.id} workspace={workspace} bots={bots} activeId={activeId} dashboard={dashboard}
                selected={!dashboard && activeWorkspaceId === workspace.id} />
            ))}
            {/* Each connected computer's shared workspaces under its own header (the remote mirror). */}
            {groups.servers.map((group) => (
              <div key={group.server.id} className="sidebar-server-group" data-testid="sidebar-server-group">
                <ServerHeader server={group.server} />
                {group.workspaces.map((workspace) => (
                  <WorkspaceGroup key={workspace.id} workspace={workspace} bots={bots} activeId={activeId} dashboard={dashboard}
                    selected={!dashboard && activeWorkspaceId === workspace.id} />
                ))}
              </div>
            ))}
          </div>
        ) : tab === 'bots' ? (
          <BotTab bots={bots} activeId={dashboard ? undefined : activeId} search={search} workspaces={workspaces}
            focus={focusBot} onFocused={clearFocusBot} />
        ) : (
          <LoopTab search={search} selectedLoopId={selectedLoopId} />
        )}
      </div>
      {botsEnabled && bots.length > 0 && <QuickBot bots={bots} />}
      {/* With no workspace listed (none yet, or none matching the search) these are the sidebar's ways in (M/WorkspaceView.swift:164-171). */}
      {tab === 'workspaces' && listed.length === 0 && (
        <div className="sidebar-add-choices">
          {addChoices.map((choice) => (
            <button key={choice.key} type="button" className="sidebar-open-folder" title={choice.tooltip} data-testid={choice.key === 'existing' ? 'sidebar-open-folder' : 'sidebar-empty-add-' + choice.key} onClick={choice.run}>
              <Icon name={choice.icon} size={14} />{choice.label}
            </button>
          ))}
        </div>
      )}
      <footer className="sidebar-footer">
        <img className="sidebar-app-icon" src={appIcon} width={20} height={20} alt="" />
        <span className="sidebar-brand">
          <span className="sidebar-brand-line"><span className="sidebar-brand-name">Mighty Code</span><BetaBadge /></span>
          <span className="sidebar-version mono" title={t('tooltip.sidebar.version', { version })}>v{version}</span>
        </span>
        <button type="button" className="icon-button sidebar-footer-button" title={t('tooltip.sidebar.help')} aria-label={t('menu.help')} onClick={() => call('openHelp')}><Icon name="circle-question-mark" size={15} /></button>
        <button type="button" className="icon-button sidebar-footer-button" title={t(theme === 'light' ? 'tooltip.sidebar.themeToDark' : 'tooltip.sidebar.themeToLight')} aria-label={t('sidebar.toggleTheme')} data-testid="theme-toggle"
          onClick={() => call('setTheme', { theme: theme === 'light' ? 'dark' : 'light' })}><Icon name={theme === 'light' ? 'moon' : 'sun'} size={15} /></button>
        <button type="button" className="icon-button sidebar-footer-button" title={t('tooltip.sidebar.settings')} aria-label={t('settings.settingsWindowTitle')} data-testid="sidebar-settings" onClick={() => call('openSettings')}>
          <Icon name="settings" size={15} />
        </button>
      </footer>
    </nav>
  );
});
