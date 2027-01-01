// The work-status page (spec section 5; MainWindow.Dashboard.cs, DashboardWorkspaces.cs) and the empty states (section 6;
// MainWindow.EmptyStates.cs). The counts, the order of the rows and their words are the host's (WorkDashboard).
// MC-585: the page opens on the work by state (what needs the person, what is under way, what ended today); by workspace is the other way
// to look at it.
import { useState, type ReactNode } from 'react';
import { workText } from '@mobile/api/my-work';
import { useServices, useStoreSelector } from '../app/context';
import { BotApprovals, WaitingRows } from '../review/WaitingRows';
import { decisionLabel, desktopWork } from '../review/waiting';
import { setReviewOpen } from '../review/queue';
import { ProviderMark } from '../conversation/ProviderMark';
import { useAddMenu, useWorkspaceAddChoices } from '../shell/addMenu';
import { keepPref, keptPref } from '../shell/botListPrefs';
import { macHost } from '../shell/menu';
import { BetaBadge, GitCapsule, MiddlePath, SidebarToggle, StatusGlyph, useCall, usePaneInfo } from '../shell/parts';
import type { DashboardModel } from '../shell/types';
import { Icon } from '../icons/Icon';
import { EndedPaneRow, RestRow, RunningRow, StuckRow } from './NowRows';
import type { NowState } from './nowGroups';
import { useNowGroups } from './useNowGroups';
import './now.css';
import { WorkViews, type WorkMode } from './WorkViews';

type By = 'state' | 'workspace' | WorkMode;
const byKey = 'mighty.dashboard.by';

function Section({ state, title, count, note, children }: { state: NowState; title: string; count: number; note?: string; children: ReactNode }) {
  return (
    <section className="now-section" aria-label={title} data-testid={'now-' + state}>
      <div className="now-head"><h2>{title}</h2><span className="now-number">{count}</span>{note && <span className="work-summary">{note}</span>}</div>
      {children}
    </section>
  );
}

function Bar({ fraction, warning }: { fraction: number; warning: boolean }) {
  return <span className="usage-bar"><span className={'usage-bar-fill' + (warning ? ' warning' : '')} style={{ width: `${Math.round(Math.min(Math.max(fraction, 0), 1) * 100)}%` }} /></span>;
}

export function Dashboard({ model, onUsage }: { model: DashboardModel; onUsage: () => void }) {
  const { t } = useServices();
  const call = useCall();
  const panes = usePaneInfo();
  const addMenu = useAddMenu();
  const text = workText(t);
  const { waiting, summary, offline } = useStoreSelector((state) => desktopWork(state.shell));
  const { groups, results, counts, now } = useNowGroups();
  const [by, setBy] = useState<By>(() => (keptPref(byKey) === 'workspace' ? 'workspace' : 'state'));
  const [filter, setFilter] = useState<NowState | null>(null);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [restOpen, setRestOpen] = useState(false);
  const look = (next: By) => { setBy(next); setFilter(null); if (next === 'state' || next === 'workspace') keepPref(byKey, next); };
  // A figure is the way to its own rows: they stand by state, whichever way the page is shown.
  const only = (state: NowState) => { setFilter(by === 'state' && filter === state ? null : state); setBy('state'); };
  const toggle = (key: string) => setOpen((keys) => {
    const next = new Set(keys);
    if (!next.delete(key)) next.add(key);
    return next;
  });
  const shows = (state: NowState) => by === 'state' && (filter === null || filter === state);
  const needsLook = counts.check > 0 || summary.checking;
  // A generic jump may pick an offline mirror or a newer approval. Each notification opens only its original pane.
  const notices = Array.from(panes.values()).flatMap(({ id, title, workspaceId, attention }) =>
    attention && !['question', 'approval'].includes(attention.kind) && !offline.has(workspaceId)
      ? [{ id, title, kind: attention.kind }] : []);
  const tiles: { key: string; state: NowState; count: number | string; label: string; tip: string }[] = [
    { key: 'waiting', state: 'check', count: counts.check || (summary.checking ? '…' : 0), label: t('dashboard.state.check'), tip: t('tooltip.dashboard.tileWaiting') },
    { key: 'running', state: 'running', count: counts.running, label: t('dashboard.state.running'), tip: t('tooltip.dashboard.tileRunning') },
    { key: 'done', state: 'ended', count: counts.ended, label: t('dashboard.state.ended'), tip: t('tooltip.dashboard.tileDone') },
    { key: 'rest', state: 'rest', count: counts.rest, label: t('dashboard.state.rest'), tip: t('tooltip.dashboard.tileRest') },
  ];
  return (
    <div className="dashboard" data-testid="dashboard">
      <div className="dashboard-heading">
        <SidebarToggle />
        <div>
          <h1 className="dashboard-title">{t('phone.dashboard.title')}</h1>
          <div className="dashboard-subtitle">{by === 'workspace' || by === 'state' ? model.subtitle : t('dashboard.scope')}</div>
        </div>
        <span className="mighty-switch dashboard-by" role="group" aria-label={t('dashboard.by.label')}>
          {(['state', 'workspace', 'map', 'time', 'all'] as const).map(mode => (
            <button key={mode} type="button" className={by === mode ? 'on' : ''} aria-pressed={by === mode}
              data-testid={'dashboard-by-' + mode} onClick={() => look(mode)}>{t('dashboard.by.' + mode)}</button>
          ))}
        </span>
      </div>
      {by !== 'state' && by !== 'workspace' ? <WorkViews mode={by} switchTo={look} /> : <>
      <div className={'dashboard-tiles' + (model.usage ? ' with-usage' : '')}>
        {tiles.map(({ key, state, count, label, tip }) => (
          <button key={key} type="button" className={'dashboard-tile ' + key + (count === 0 ? ' zero' : '')} title={tip} data-testid={'dashboard-stat-' + key}
            aria-pressed={by === 'state' && filter === state} onClick={() => only(state)}>
            <span className="dashboard-tile-count">{count}</span>
            <span className="dashboard-tile-label">{label}</span>
          </button>
        ))}
        {model.usage && (
          <button type="button" className="dashboard-usage" title={t('tooltip.dashboard.usage')} onClick={onUsage} data-testid="dashboard-usage">
            <span className="dashboard-usage-top"><strong>{t('dashboard.usage.title')}</strong><span>{t('dashboard.usage.shared')}</span></span>
            {model.usage.map((card) => (
              <span key={card.provider} className="dashboard-usage-row">
                <span className="dashboard-usage-name"><ProviderMark provider={card.provider} size={12} />{card.name}</span>
                {card.bars.map((bar) => (
                  <span key={bar.label} className="dashboard-usage-window">{bar.label}<Bar fraction={bar.fraction} warning={bar.warning} /><strong>{bar.percent}</strong></span>
                ))}
              </span>
            ))}
          </button>
        )}
      </div>
      {(by === 'workspace' || filter === 'check' || (filter === null && needsLook)) && <section className="dashboard-work" aria-label={t('dashboard.state.check')} data-testid="dashboard-work">
        <div className="work-heading">
          <h2>{t('dashboard.state.check')}</h2>
          <span className="work-summary" role="status">{decisionLabel(summary, text) || (counts.check > 0 ? '' : text.empty)}</span>
          <div className="work-links">
            <BotApprovals />
            {results > 0 && (
              <button type="button" className="work-link" data-testid="work-results" onClick={() => setReviewOpen(true)}>
                <Icon name="clipboard-check" size={14} />{text.results(results)}
              </button>
            )}
          </div>
        </div>
        <WaitingRows panes={waiting} />
        {groups.stuck.length > 0 && <div className="now-rows">{groups.stuck.map((row) => <StuckRow key={row.key} row={row} model={model} now={now} />)}</div>}
      </section>}
      {notices.length > 0 && (filter === null || filter === 'check') && <div className="dashboard-notices">
        {notices.map((pane) => (
          <button type="button" key={pane.id} className="dashboard-attention" data-testid="dashboard-attention" data-pane-id={pane.id}
            title={t('tooltip.dashboard.openPane', { title: pane.title })}
            onClick={() => { call('hideDashboard'); call('selectSession', { id: pane.id }); }}>
            <span className="sidebar-attention-dot" aria-hidden="true" />
            <span>{t('attention.kind.' + pane.kind)} · {pane.title}</span>
          </button>
        ))}
      </div>}
      {model.workspaces.length === 0 && <div className="dashboard-empty">{t('dashboard.empty')}</div>}
      {shows('running') && (model.workspaces.length > 0 || counts.running > 0) && (
        <Section state="running" title={t('dashboard.state.running')} count={counts.running}>
          {groups.running.length === 0 ? <p className="now-none">{t('dashboard.running.none')}</p> : (
            <div className="now-rows">
              {groups.running.map((row) => <RunningRow key={row.key} row={row} model={model} now={now} open={open.has(row.key)} onToggle={() => toggle(row.key)} />)}
            </div>
          )}
        </Section>
      )}
      {shows('ended') && (counts.ended > 0 || filter === 'ended') && (
        <Section state="ended" title={t('dashboard.state.ended')} count={counts.ended}>
          {counts.ended === 0 ? <p className="now-none">{t('dashboard.ended.none')}</p> : (
            <div className="now-rows">{groups.ended.map((row) => <EndedPaneRow key={row.key} row={row} />)}</div>
          )}
        </Section>
      )}
      {shows('rest') && (counts.rest > 0 || filter === 'rest') && (
        <section className="now-section" aria-label={t('dashboard.state.rest')} data-testid="now-rest">
          <button type="button" className="now-head now-fold" aria-expanded={restOpen || filter === 'rest'} disabled={filter === 'rest'} onClick={() => setRestOpen(!restOpen)}>
            <Icon name={restOpen || filter === 'rest' ? 'chevron-down' : 'chevron-right'} size={14} />
            <h2>{t('dashboard.state.rest')}</h2><span className="now-number">{counts.rest}</span><span className="work-summary">{t('dashboard.rest.note')}</span>
          </button>
          {(restOpen || filter === 'rest') && counts.rest > 0 && <div className="now-rows">{groups.rest.map((pane) => <RestRow key={pane.id} pane={pane} />)}</div>}
        </section>
      )}
      {by === 'workspace' && model.workspaces.map((workspace) => (
        <section key={workspace.id} className="dashboard-workspace" data-testid="dashboard-workspace">
          <div className="dashboard-workspace-head">
            <button type="button" className="dashboard-workspace-name" title={t('tooltip.dashboard.openWorkspace', { workspace: workspace.name })} onClick={() => call('selectWorkspace', { id: workspace.id })}>{workspace.name}</button>
            <MiddlePath path={workspace.path} className="mono" />
            {workspace.git && <GitCapsule git={workspace.git} />}
            <span className="spacer" />
            {workspace.local && <button type="button" className="dashboard-button" title={t('tooltip.dashboard.openFiles')} onClick={() => call('openFiles', { workspaceId: workspace.id })}><Icon name="folder" size={13} weight={1.75} />{t('files.pane.title')}</button>}
            <button type="button" className="dashboard-button strong" title={t('workspace.addPaneHelp')} aria-label={t('workspace.addPaneAccessibility', { workspace: workspace.name })}
              onClick={(event) => addMenu(event.currentTarget, { workspaceId: workspace.id })}><Icon name="plus" size={13} weight={2.4} />{t('workspace.addPane')}</button>
          </div>
          {workspace.rows.length === 0 ? <div className="dashboard-none">{t('phone.workspaces.noSessions')}</div> : (
            <div className="dashboard-rows">
              {workspace.rows.map((id) => {
                const info = panes.get(id);
                if (!info) return null;
                return (
                  <button key={id} type="button" className="dashboard-row" data-session-id={id} title={t('tooltip.dashboard.openPane', { title: info.title })} onClick={() => { call('hideDashboard'); call('selectSession', { id }); }}>
                    <StatusGlyph tone={info.tone} size={18} kind={info.kind} />
                    <span className="dashboard-row-text">
                      <span className={'dashboard-row-title' + (info.settled ? '' : ' strong')}>{info.title}</span>
                      <span className="dashboard-row-meta">
                        {info.kind === 'claude' && <><ProviderMark provider={info.provider} size={12} /><span>{info.agentLabel ?? info.provider}</span>{info.beta && <BetaBadge />}</>}
                        <span>{info.dashMeta}</span>
                        {/* MC-28: a forked pane names its source (its title now, or as saved when it is closed). */}
                        {info.forkedFrom && <span className="dashboard-row-fork"><Icon name="git-fork" size={11} weight={2.2} />{t('fork.label', { title: panes.get(info.forkedFrom.paneId)?.title ?? info.forkedFrom.title })}</span>}
                        {info.kind === 'shell' && <span className="tone-text-wait strong">{t('phone.card.localTerminal')}</span>}
                      </span>
                      {info.activity && <span className={'dashboard-row-activity mono' + (info.activityError ? ' tone-text-err' : '')}>{info.activity}</span>}
                    </span>
                    {info.dashWait && <span className="dashboard-row-wait tone-text-wait">{offline.has(info.workspaceId) ? text.checking : info.dashWait}</span>}
                  </button>
                );
              })}
            </div>
          )}
        </section>
      ))}
      </>}
    </div>
  );
}

/** No project yet (BuildWelcome; M/WorkspaceView.swift welcome): the split mark, the title, the two lines, the three add buttons and the connect one, the shortcuts, and the platform line at the foot. */
export function Welcome({ setupNeeded }: { setupNeeded: boolean }) {
  const { t } = useServices();
  const call = useCall();
  const addChoices = useWorkspaceAddChoices();
  // The Mac's own words and keys (⌘O, "macOS 앱"), as the Swift welcome has them; Windows keeps Ctrl+O.
  // Each key is written whole, so check-locales.js sees both.
  const mac = macHost();
  return (
    <div className="welcome" data-testid="welcome">
      <div className="welcome-toggle"><SidebarToggle /></div>
      <span className="welcome-spacer" />
      <Icon name="columns-2" size={58} weight={0.9} className="welcome-mark" />
      <h1 className="welcome-title">{t('layout.welcome.title')}</h1>
      <p className="welcome-body">{t(mac ? 'layout.welcome.bodyMac' : 'layout.welcome.body')}</p>
      {/* The three ways to add a workspace (the existing folder first), then the other ways in (M/WorkspaceView.swift:587-608). */}
      <div className="welcome-choices">
        <div className="welcome-buttons">
          {addChoices.map((choice) => choice.key === 'existing'
            ? <button key={choice.key} type="button" className="accent-button with-icon" title={choice.tooltip} data-testid="welcome-open-folder" onClick={choice.run}><Icon name={choice.icon} size={15} />{t('layout.welcome.openProject')}</button>
            : <button key={choice.key} type="button" className="plain-button with-icon" title={choice.tooltip} data-testid={'welcome-' + choice.key} onClick={choice.run}><Icon name={choice.icon} size={14} />{choice.label}</button>)}
        </div>
        <div className="welcome-buttons">
          <button type="button" className="plain-button with-icon" title={t('tooltip.welcome.connectRemote')} onClick={() => call('connectRemote')}><Icon name="globe" size={14} />{t('remote.menu.connect')}</button>
          {setupNeeded && <button type="button" className="plain-button" title={t('tooltip.welcome.openSetup')} onClick={() => call('openSetup')}>{t('setup.title')}</button>}
        </div>
      </div>
      <div className="welcome-note welcome-shortcuts">{t(mac ? 'layout.welcome.shortcutsMac' : 'layout.welcome.shortcuts')}</div>
      <span className="welcome-spacer" />
      <div className="welcome-note welcome-footer">{t(mac ? 'layout.welcome.footerMac' : 'layout.welcome.footer')}</div>
    </div>
  );
}

/** A project without panes (BuildEmptyPanes). */
export function EmptyPanes() {
  const { t } = useServices();
  const call = useCall();
  return (
    <div className="empty-panes" data-testid="empty-panes">
      <h2>{t('layout.empty.addPane')}</h2>
      <p>{t('layout.empty.addPaneDetail')}</p>
      <button type="button" className="accent-button" title={t('tooltip.emptyPanes.newAgent')} onClick={() => call('newPane', { kind: 'claude' })}>{t('workspace.newAgentPane', { provider: 'Claude' })}</button>
    </div>
  );
}
