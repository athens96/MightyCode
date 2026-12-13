// The detail column's top and bottom (spec sections 1 and 7; MainWindow.Shell.cs, AppUpdate.cs, AccountUsage.cs): the update
// countdown, the resource band, the error banner, the workspace header, the status bar and the usage popover. Their words
// are the WinUI frame's own (the host reads them from the same parts it keeps current).
import { memo, useEffect, useRef } from 'react';
import { shallowEqual, useServices, useStoreSelector } from '../app/context';
import { ProviderMark } from '../conversation/ProviderMark';
import { webUrl } from '../conversation/references';
import { SidebarToggle } from '../dashboard/Dashboard';
import { openNotices } from './ReportBox';
import { BetaBadge, GitCapsule, MiddlePath, StatusCounts, useCall, useMenu, type MenuItem } from './parts';
import type { HeaderModel, ShellModel, UsageDetails } from './types';
import { usePageOverlay } from './overlay';
import { Icon } from '../icons/Icon';
import { ModeSwitch } from '../jarvis/ModeSwitch';
import { Pending } from '../pending/Pending';
import { hostCapabilities } from '../slot/host';

export const Banners = memo(function Banners({ shell }: { shell?: ShellModel }) {
  const { t } = useServices();
  const call = useCall();
  const selected = useStoreSelector(
    (state) => ({
      countdown: state.shell?.countdown,
      resource: state.shell?.resource,
      resourceAction: state.shell?.resourceAction,
      error: state.shell?.error,
    }),
    shallowEqual,
    shell !== undefined,
  );
  const countdown = shell ? shell.countdown : selected.countdown;
  const resource = shell ? shell.resource : selected.resource;
  const resourceAction = shell ? shell.resourceAction : selected.resourceAction;
  const error = shell ? shell.error : selected.error;
  return (
    <>
      {countdown && (
        <div className="banner banner-update" data-testid="update-countdown">
          <span className="banner-text">{countdown}</span>
          <button type="button" className="plain-button" title={t('tooltip.update.later')} onClick={() => call('postponeUpdate')}>{t('appUpdate.countdown.later')}</button>
          <button type="button" className="accent-button" title={t('tooltip.update.restartNow')} onClick={() => call('restartForUpdate')}>{t('appUpdate.countdown.restartNow')}</button>
        </div>
      )}
      {resource && (
        <div className="banner banner-warning" data-testid="resource-banner">
          <span className="banner-text selectable">{resource}</span>
          {resourceAction && <button type="button" className="accent-button" data-testid="resource-action" onClick={() => call('diskCleanupOpen')}>{resourceAction}</button>}
          <button type="button" className="icon-button" aria-label={t('window.warning.dismiss')} title={t('window.warning.dismiss')} onClick={() => call('dismissResource')}>×</button>
        </div>
      )}
      {error && (
        <div className="banner banner-error" role="alert" data-testid="error-banner">
          <span className="banner-text selectable">{error}</span>
          <button type="button" className="icon-button" aria-label={t('window.error.dismiss')} title={t('window.error.dismiss')} onClick={() => call('dismissError')}>×</button>
        </div>
      )}
    </>
  );
});

const layoutPresets = ['grid', 'columns', 'focus', 'tabs', 'custom'] as const;

/**
 * The workspace header (M/WorkspaceView.swift workspaceHeader): the sidebar toggle, the name over the path and the Git badge,
 * the long status counts, then the layout presets (the Mac's View menu; Windows has no menu bar) and the files pane's folder.
 */
export const WorkspaceHeader = memo(function WorkspaceHeader({ header, counts, layoutMode }: { header: HeaderModel; counts: ShellModel['workspaces'][number]['counts'] | undefined; layoutMode: string }) {
  const { t } = useServices();
  const call = useCall();
  const menu = useMenu();
  const rename: MenuItem[] = [{ label: t('menu.renameWorkspace'), action: () => call('renameWorkspace', { id: header.id }) }];
  const copy: MenuItem[] = [{ label: t('pane.copyButton'), action: () => void navigator.clipboard?.writeText(header.path).catch(() => {}) }];
  const presets: MenuItem[] = layoutPresets.map((preset) => ({
    label: t('layout.mode.' + preset), testId: 'layout-preset-' + preset, icon: preset === layoutMode ? <Icon name="check" size={12} /> : undefined,
    action: () => call('applyLayoutPreset', { preset }),
  }));
  const layoutLabel = t('layout.mode.' + layoutMode);
  return (
    <header className="workspace-header" data-testid="workspace-header" onContextMenu={(event) => menu.atPointer(event, rename)}>
      <SidebarToggle />
      <div className="workspace-header-text">
        <div className="workspace-header-line">
          <span className="workspace-header-name" title={t('tooltip.header.workspaceName')}>{header.name}</span>
          {header.remoteHost && <span className="capsule quiet" title={t('tooltip.header.remoteHost', { host: header.remoteHost })}>{header.remoteHost}</span>}
        </div>
        <div className="workspace-header-line">
          <span onContextMenu={(event) => menu.atPointer(event, copy)} className="workspace-header-path-box" title={header.path + '\n' + t('tooltip.header.workspacePath')}><MiddlePath path={header.path} className="workspace-header-path mono" /></span>
          {header.git && (
            <GitCapsule
              git={header.git}
              onClick={import.meta.env.MODE === 'tauri' && !header.remoteHost ? () => window.dispatchEvent(new CustomEvent('mighty:open-git-workbench', { detail: { workspaceId: header.id } })) : undefined}
            />
          )}
        </div>
      </div>
      {counts && <StatusCounts counts={counts} long />}
      <button type="button" className="icon-button header-icon-button" title={t('tooltip.header.layout', { mode: layoutLabel })} aria-label={layoutLabel} data-testid="layout-select"
        onClick={(event) => menu.under(event.currentTarget, presets)}><Icon name="layout-grid" size={15} weight={1.5} /></button>
      <button type="button" className="icon-button header-icon-button" disabled={!header.filesEnabled} title={header.filesHelp} aria-label={t('menu.showFiles')} data-testid="open-files"
        onClick={() => call('openFiles', { workspaceId: header.id })}><Icon name="folder" size={16} weight={1.5} /></button>
      <button type="button" className="icon-button header-icon-button" disabled={!header.workMapEnabled} title={header.workMapHelp} aria-label={t('workMap.open')} data-testid="open-workmap"
        onClick={() => call('openWorkMap', { workspaceId: header.id })}><Icon name="map" size={16} weight={1.5} /></button>
      {/* 대화 검색 (the Rust host's): this computer's session records, so not for a remote workspace (M/WorkspaceView.swift). */}
      {import.meta.env.MODE === 'tauri' && (
        <>
          <button type="button" className="icon-button header-icon-button" disabled={Boolean(header.remoteHost)} aria-label={t('projectTasks.open')} data-testid="open-task-runner"
            title={t('projectTasks.open')}
            onClick={() => window.dispatchEvent(new CustomEvent('mighty:open-tasks', { detail: { workspaceId: header.id } }))}><Icon name="play" size={15} weight={1.5} /></button>
          <button type="button" className="icon-button header-icon-button" disabled={Boolean(header.remoteHost)} aria-label={t('agentContext.open')} data-testid="open-agent-context"
            title={t('agentContext.open')}
            onClick={() => window.dispatchEvent(new CustomEvent('mighty:open-agent-context', { detail: { workspaceId: header.id } }))}><Icon name="brain" size={16} weight={1.5} /></button>
          <button type="button" className="icon-button header-icon-button" aria-label={t('sharedMemory.open')} data-testid="open-shared-memory"
            title={t('sharedMemory.open')}
            onClick={() => window.dispatchEvent(new CustomEvent('mighty:open-shared-memory', { detail: { workspaceId: header.id } }))}><Icon name="brain-circuit" size={16} weight={1.5} /></button>
          <button type="button" className="icon-button header-icon-button" disabled={Boolean(header.remoteHost)} aria-label={t('integrations.open')} data-testid="open-issue-picker"
            title={t('integrations.open')}
            onClick={() => window.dispatchEvent(new CustomEvent('mighty:open-issues', { detail: { workspaceId: header.id, settingsOpen: false } }))}><Icon name="list-todo" size={16} weight={1.5} /></button>
          <button type="button" className="icon-button header-icon-button" disabled={Boolean(header.remoteHost)} aria-label={t('conversationSearch.open')} data-testid="open-conversation-search"
            title={header.remoteHost ? t('conversationSearch.remote') : t('conversationSearch.open') + (hostCapabilities()?.platform === 'macos' ? ' (⇧⌘F)' : ' (Ctrl+Shift+F)')}
            onClick={() => call('openConversationSearch', { workspaceId: header.id })}><Icon name="search" size={16} weight={1.5} /></button>
        </>
      )}
    </header>
  );
});

function UsagePopover({ usage, onClose }: { usage: UsageDetails; onClose: () => void }) {
  const { t } = useServices();
  const call = useCall();
  const element = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  usePageOverlay(true);
  useEffect(() => {
    call('usageRefresh', { force: false });
  }, [call]);
  useEffect(() => {
    const close = (event: Event) => { if (!(event.target instanceof Node && element.current?.contains(event.target)) && !(event.target instanceof Element && event.target.closest('[data-usage-chips]'))) onCloseRef.current(); };
    const key = (event: KeyboardEvent) => { if (event.key === 'Escape') onCloseRef.current(); };
    window.addEventListener('mousedown', close, true); window.addEventListener('keydown', key, true);
    return () => { window.removeEventListener('mousedown', close, true); window.removeEventListener('keydown', key, true); };
  }, []);
  return (
    <div className="usage-popover popover width-s" ref={element} role="dialog" data-page-overlay="" aria-label={usage.title} data-testid="usage-popover">
      <div className="usage-head">
        <strong>{usage.title}</strong>
        <button type="button" className="icon-button" disabled={usage.refreshing} aria-label={usage.refreshLabel} title={usage.refreshTooltip} onClick={() => call('usageRefresh', { force: true })}>
          {usage.refreshing ? <Pending busy showsLabel={false} /> : '↻'}
        </button>
      </div>
      {usage.cards.map((card) => {
        const resetUrl = card.reset ? webUrl(card.reset.url) : null;
        return (
          <div key={card.provider} className="usage-card">
            <div className="usage-card-title"><ProviderMark provider={card.provider} size={13} /><strong aria-label={card.title}>{card.name}</strong>{card.beta && <BetaBadge />}<span className="spacer" />{card.account && <span className="quiet">{card.account}</span>}</div>
            {card.windows.map((w, index) => (
              <div key={index} className="usage-window">
                <div className="usage-window-line"><span>{w.label}</span><span>{w.used}</span></div>
                <span className="usage-bar"><span className={'usage-bar-fill' + (w.warning ? ' warning' : '')} style={{ width: `${Math.round(Math.min(Math.max(w.fraction, 0), 1) * 100)}%` }} /></span>
                {w.reset && <div className="quiet small">{w.reset}</div>}
              </div>
            ))}
            {card.detail && <div className="quiet small">{card.detail}</div>}
            {card.note && <div className="quiet">{card.note}</div>}
            {card.reset && (
              <div className="usage-reset">
                <div className="strong">{card.reset.title}</div>
                {card.reset.rows.map((row) => <div key={row.program}><div className="quiet small">{row.label}</div><div>{row.text}</div></div>)}
                <button type="button" className="link-button" title={resetUrl ?? undefined} disabled={!resetUrl} onClick={() => { if (resetUrl) call('openUrl', { url: resetUrl }); }}>{card.reset.link}</button>
              </div>
            )}
            {card.checkedAt && <div className="tertiary small">{card.checkedAt}</div>}
          </div>
        );
      })}
      {usage.direct && (
        <label className="usage-direct" title={usage.direct.description}>
          <span><span>{usage.direct.label}</span><span className="quiet small">{usage.direct.description}</span></span>
          <input type="checkbox" role="switch" title={usage.direct.description} checked={usage.direct.on} onChange={(event) => call('usageDirect', { on: event.target.checked })} />
        </label>
      )}
      <div className="quiet small">{usage.shared}</div>
      {import.meta.env.MODE === 'tauri' && (
        <button
          type="button"
          className="link-button"
          data-testid="open-usage-report"
          onClick={() => {
            onClose();
            window.dispatchEvent(new CustomEvent('mighty:open-usage-report'));
          }}
        >
          {t('usage.openDashboard')}
        </button>
      )}
    </div>
  );
}

export const StatusBar = memo(function StatusBar({ shell, usageOpen, setUsageOpen }: { shell?: ShellModel; usageOpen: boolean; setUsageOpen: (open: boolean) => void }) {
  const { t } = useServices();
  const call = useCall();
  const selected = useStoreSelector(
    (state) => ({
      status: state.shell?.status,
      automationPaused: state.shell?.automationPaused,
      usage: state.shell?.usage,
      companion: state.shell?.companion,
      noticesUnread: state.shell?.noticesUnread ?? 0,
      botReportsUnread: state.shell?.botReportsUnread ?? 0,
      automationApprovals: state.shell?.automationApprovals ?? 0,
    }),
    shallowEqual,
    shell !== undefined,
  );
  const status = shell ? shell.status : selected.status;
  if (!status) return null;
  const automationPaused = shell ? shell.automationPaused : selected.automationPaused;
  const usage = shell ? shell.usage : selected.usage;
  const companion = shell ? shell.companion : selected.companion;
  const noticesUnread = shell ? (shell.noticesUnread ?? 0) : selected.noticesUnread;
  const botReportsUnread = shell ? (shell.botReportsUnread ?? 0) : selected.botReportsUnread;
  const automationApprovals = shell ? (shell.automationApprovals ?? 0) : selected.automationApprovals;
  return (
    <footer className="status-bar" data-testid="status-bar">
      <ModeSwitch compact />
      {/* MC-110: a local workspace shows nothing here once its runtime is known; the checks, a remote's connection and a mirror's words stay. */}
      {(status.mirror ?? status.machine) && (
        <>
          {status.remote === undefined
            ? <Icon name="monitor" size={12} weight={1.75} />
            : <span className={'status-remote-dot' + (status.remote ? ' connected' : '')} />}
          {/* A mirror workspace's words: "원격 · {host}에서 실행 중 · {state}" (M/WorkspaceView.swift status-remote-host). */}
          <span className="status-machine" title={status.remote === undefined ? t('tooltip.status.localMachine') : status.mirror ?? status.machine} data-testid="status-machine">{status.mirror ?? status.machine}</span>
        </>
      )}
      <span className="spacer" />
      <span data-testid="status-panes" title={t('tooltip.status.panes')}>{status.panes}</span>
      <span className="status-dot-sep">·</span>
      <span data-testid="status-running" title={t('tooltip.status.running')}>{status.running}</span>
      {status.update && <button type="button" className="status-update" title={status.updateHelp} onClick={() => call('openSettings')}>{status.update}</button>}
      {status.staged && (
        <span className="status-update">
          {status.staged}
          <button type="button" className="link-button" title={t('tooltip.update.restartNow')} onClick={() => call('restartForUpdate')}>{t('window.status.updateRestartNow')}</button>
        </span>
      )}
      {status.setup && <button type="button" className="status-update" title={t('tooltip.status.setup')} onClick={() => call('openSetup')}>{t('setup.finishedBadge')}</button>}
      {/* MC-183: 모두 멈춤 is on: nothing starts on its own; one click resumes. */}
      {automationPaused && (
        <span className="status-paused" role="status" data-testid="status-bots-paused" title={t('automation.paused.banner')}>
          <span className="tone-dot dot-wait" aria-hidden="true" />
          {t('automation.paused.short')}
          <button type="button" className="link-button" data-testid="status-bots-resume" onClick={() => call('botsPause', { on: false })}>{t('automation.paused.resume')}</button>
        </span>
      )}
      {status.chips && (
        <>
          <span className="status-divider" />
          <span className="status-usage-group">
            <button type="button" className="status-chips" data-usage-chips aria-label={status.chipsTitle} title={status.chipsTooltip} aria-expanded={usageOpen}
              onClick={() => setUsageOpen(!usageOpen)} data-testid="usage-chips">
              {status.chips.map((chip) => (
                <span key={chip.provider} className="usage-chip" aria-label={chip.name}>
                  <ProviderMark provider={chip.provider} size={10} />
                  {chip.words.map((word, index) => <span key={index} className={word.warning ? 'tone-text-wait' : ''}>{word.text}</span>)}
                </span>
              ))}
            </button>
            <button type="button" className="status-usage-refresh" data-usage-chips disabled={Boolean(usage?.refreshing)}
              aria-label={usage?.refreshLabel ?? t('windows.accountUsage.refreshAccessibilityLabel')}
              title={usage?.refreshTooltip ?? t('windows.accountUsage.refreshTooltip')}
              data-testid="status-usage-refresh" onClick={() => call('usageRefresh', { force: true })}>
              {usage?.refreshing ? <Pending busy showsLabel={false} /> : <Icon name="refresh-cw" size={11} weight={2} />}
            </button>
          </span>
        </>
      )}
      {companion && (
        <span className="status-companion">
          {/* MC-92: a right click on the paw opens the pet's status popover (the capsule that did is gone; the bell has its place). */}
          <button type="button" className={'status-paw' + (companion.petOn ? ' on' : '')} aria-pressed={companion.petOn} aria-label={companion.petLabel || undefined}
            title={companion.petHelp ?? companion.petLabel} data-testid="companion-toggle" onClick={() => call('companionToggle')}
            onContextMenu={(event) => { event.preventDefault(); call('companionStatus'); }}>
            <Icon name="paw-print" size={13} weight={1.75} fill={companion.petOn} />
          </button>
        </span>
      )}
      {/* MC-90, MC-92: the 알림 함's bell at the bar's right end, where the pet's status capsule stood; unread notices and reports on it. */}
      <NoticeBell general={noticesUnread} bots={botReportsUnread} approvals={automationApprovals} />
      {usageOpen && usage && <UsagePopover usage={usage} onClose={() => setUsageOpen(false)} />}
    </footer>
  );
});

/** MC-90: the status bar's bell: opens the 알림 함 (the tab with unread notices first); its count is every unread notice and report. */
const NoticeBell = memo(function NoticeBell({ general, bots, approvals }: { general: number; bots: number; approvals: number }) {
  const { t } = useServices();
  // MC-99: an approval waiting counts as one to read.
  const unread = general + bots + approvals;
  const words = unread > 0 ? t('notice.bellUnread', { count: unread }) : t('notice.bell');
  return (
    <button type="button" className={'status-bell' + (unread > 0 ? ' unread' : '')} title={words} aria-label={words} data-testid="notices-bell" onClick={openNotices}>
      <Icon name="bell" size={13} weight={1.75} />
      {unread > 0 && <span className="status-bell-count">{unread > 99 ? '99+' : unread}</span>}
    </button>
  );
});
