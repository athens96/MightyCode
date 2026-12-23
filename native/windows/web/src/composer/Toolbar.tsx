import { memo, useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { usePopover } from '../shell/popover';
import { useServices } from '../app/context';
import { useOffers } from '../app/offers';
import { ProviderMark } from '../conversation/ProviderMark';
import { clearUnsupported, contextLabel, unsupportedSettings, type MenuName, type MenuRow, type Pills, type RunSettingsInfo, type RunSettingsValues, type SessionInfo } from './menus';
import { usePageOverlay } from '../shell/overlay';
import { BetaBadge } from '../shell/parts';
import { Icon, type IconName } from '../icons/Icon';
import type { Translate } from '../i18n/locale';
import type { WorktreeAgent } from './types';
import { runSettingsEnter } from './keys';

/** A toolbar narrower than this folds effort, permission and Fast into one options menu (ArrangeComposer's overflow). */
const narrowToolbar = 420;

type Open = { kind: 'menu'; name: MenuName; rows: MenuRow[] } | { kind: 'runSettings'; info: RunSettingsInfo } | { kind: 'sessionInfo'; info: SessionInfo } | null;

export { usePopover };

/** A popover menu's rows (the WinUI MenuFlyout's, read row by row): headers, separators, choices, actions and submenus. */
export function MenuList({ rows, path, choose }: { rows: MenuRow[]; path: number[]; choose: (path: number[], row: MenuRow) => void }) {
  const [opened, setOpened] = useState<number | null>(null);
  return (
    <>
      {rows.map((row, index) => {
        const at = [...path, index];
        switch (row.kind) {
          case 'separator': return <div key={index} className="menu-separator" role="separator" />;
          case 'header': return <div key={index} className="menu-header">{row.text}</div>;
          // The built-in or a kept model list, and why the read failed as its help (MainWindow.cs MenuNote).
          case 'note': return <div key={index} className="menu-note" title={row.help ?? undefined}>{row.text}</div>;
          case 'submenu':
            return (
              <div key={index} className="menu-submenu">
                <button type="button" role="menuitem" className="menu-row" disabled={!row.enabled} aria-expanded={opened === index} onClick={() => setOpened(opened === index ? null : index)}>
                  <span className="menu-check" />{row.text}<span className="menu-chevron">›</span>
                </button>
                {opened === index && <div className="menu-nested"><MenuList rows={row.items} path={at} choose={choose} /></div>}
              </div>
            );
          default: {
            const enabled = row.kind === 'runSettings' ? true : row.enabled;
            const checked = row.kind === 'choice' && row.checked;
            const help = row.kind === 'choice' || row.kind === 'action' ? row.help ?? undefined : undefined;
            const shortcut = row.kind === 'action' ? row.shortcut ?? undefined : undefined;
            return (
              <button key={index} type="button" role={row.kind === 'choice' ? 'menuitemradio' : 'menuitem'} aria-checked={row.kind === 'choice' ? checked : undefined} className="menu-row" disabled={!enabled} title={help} onClick={() => choose(at, row)}>
                <span className="menu-check">{checked ? '✓' : ''}</span>
                <span>{row.text}</span>
                {shortcut && <span className="menu-shortcut">{shortcut}</span>}
              </button>
            );
          }
        }
      })}
    </>
  );
}

export function RunSettingsPopover({ paneId, info, busy = info.held, close }: { paneId: string; info: RunSettingsInfo; busy?: boolean; close: () => void }) {
  const { bridge, t } = useServices();
  const [values, setValues] = useState<RunSettingsValues>(info.values);
  const [problem, setProblem] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const applying = useRef(false);
  // The live composer state wins over the opening snapshot, including when a mobile send starts or the queue finishes.
  const held = busy || saving;
  const ref = usePopover(close);
  const set = (change: Partial<RunSettingsValues>) => setValues((current) => ({ ...current, ...change }));
  const apply = async () => {
    if (busy || applying.current) return;
    applying.current = true; setSaving(true); setProblem(null);
    try {
      const refusal = await bridge.call<string | null>('applyRunSettings', { paneId, ...values });
      if (refusal !== null && refusal !== undefined) setProblem(refusal);
      else close();
    } catch (failure) {
      setProblem(failure instanceof Error ? failure.message : String(failure));
    } finally {
      applying.current = false; setSaving(false);
    }
  };
  return (
    <div ref={ref} className="composer-popover popover width-l run-settings" data-testid="run-settings" data-page-overlay="" role="dialog" aria-label={t('settings.run.title')} onKeyDown={(event) => {
      if (event.key !== 'Enter' || event.target instanceof HTMLButtonElement || event.target instanceof HTMLSelectElement) return;
      const action = runSettingsEnter({ ...event, keyCode: event.nativeEvent.keyCode, isComposing: event.nativeEvent.isComposing });
      if (action === 'pass') return;
      event.preventDefault();
      if (action === 'apply' && !held) void apply();
    }}>
      <div className="popover-head popover-header">
        <span className="dialog-icon" aria-hidden="true"><Icon name="sliders-horizontal" size={18} weight={1.8} /></span>
        <div className="dialog-heading"><strong>{t('settings.run.title')}</strong><span className="dialog-subtitle">{info.provider}{info.beta && <BetaBadge />}</span></div>
      </div>
      <fieldset className="popover-body run-settings-fields" disabled={held}>
        <section>
          <div className="popover-strong">{info.model}</div>
          {info.modelDescription && <div className="popover-quiet">{info.modelDescription}</div>}
          <div className="popover-quiet">{info.modelSource}</div>
        </section>
        <section>
          <div className="popover-strong">{info.permission}</div>
          <div className="popover-quiet">{info.permissionDescription}</div>
          {info.approval && <div className="popover-quiet">{info.approval}</div>}
          {info.fastSupported && <div className="popover-quiet">{t('settings.run.fastModeNote')}</div>}
        </section>
        {info.webSearch && (
          <section>
            <label className="popover-field" title={t('tooltip.runSettings.webSearch')}>
              <span>{t('settings.run.webSearchLabel')}</span>
              <select title={t('tooltip.runSettings.webSearch')} value={values.webSearch} onChange={(event) => set({ webSearch: event.target.value })}>
                {[['default', 'settings.run.webSearchDefault'], ['disabled', 'settings.run.webSearchOff'], ['cached', 'settings.run.webSearchCached'], ['live', 'settings.run.webSearchLive']].map(([value, key]) => <option key={value} value={value}>{t(key!)}</option>)}
              </select>
            </label>
            <div className="popover-quiet">{info.searchDescriptions[values.webSearch] ?? ''}</div>
          </section>
        )}
        {info.networkAccess && (
          <section>
            <label className="popover-field" title={t('tooltip.runSettings.network')}>
              <span>{t('settings.run.shellNetworkToggle')}</span>
              <input type="checkbox" role="switch" title={t('tooltip.runSettings.network')} checked={values.networkAccess} disabled={!info.networkAllowed} onChange={(event) => set({ networkAccess: event.target.checked })} />
            </label>
            <div className="popover-quiet">{info.networkNote}</div>
          </section>
        )}
        {(info.maxTurns || info.maxBudgetUsd) && (
          <section>
            <div className="popover-strong">{t('settings.run.limitsTitle')}</div>
            {info.maxTurns && <label className="popover-stack" title={t('tooltip.runSettings.maxTurns')}><span>{t('settings.run.maxTurnsLabel')}</span><input inputMode="numeric" title={t('tooltip.runSettings.maxTurns')} value={values.maxTurns} placeholder={t('settings.run.unlimitedPlaceholder')} onChange={(event) => set({ maxTurns: event.target.value })} /></label>}
            {info.maxBudgetUsd && <label className="popover-stack" title={t('tooltip.runSettings.maxBudget')}><span>{t('settings.run.maxBudgetLabel')}</span><input inputMode="decimal" title={t('tooltip.runSettings.maxBudget')} value={values.maxBudgetUsd} placeholder={t('settings.run.unlimitedPlaceholder')} onChange={(event) => set({ maxBudgetUsd: event.target.value })} /></label>}
            <div className="popover-quiet">{t('settings.run.limitsNote')}</div>
          </section>
        )}
        {unsupportedSettings(info, values) && (
          <section>
            <div className="popover-quiet">{t('settings.run.unsupportedNotice')}</div>
            <button type="button" className="composer-text-button" title={t('tooltip.runSettings.resetUnsupported')} onClick={() => setValues(clearUnsupported(info, values))}>{t('settings.run.unsupportedResetButton')}</button>
          </section>
        )}
      </fieldset>
      {busy && <div className="popover-quiet run-settings-held" role="status">{t('phone.session.settingsLocked')}</div>}
      {problem && <div className="popover-problem" role="alert">{problem}</div>}
      <div className="popover-foot popover-footer">
        <span className="dialog-status">{t('settings.run.appliesNextRequest')}</span>
        <button type="button" className="btn" title={t('tooltip.runSettings.cancel')} data-testid="run-settings-cancel" onClick={close}>{t('settings.run.cancelButton')}</button>
        <button type="button" className="btn primary" title={t('tooltip.runSettings.apply')} data-testid="run-settings-apply" disabled={held} onClick={() => void apply()}>{t('settings.run.applyButton')}</button>
      </div>
    </div>
  );
}

/** The context ring (M/SessionInfoViews.swift SessionContextRing): a 2pt track, the used share in the accent (amber from 95%), the percent. */
export function ContextRing({ percent, size }: { percent: number | null; size: number }) {
  const r = (size - 2) / 2;
  const length = 2 * Math.PI * r;
  const share = percent === null ? 0 : Math.min(1, Math.max(0, percent / 100));
  return (
    <svg className={'context-ring-mark' + (percent !== null && percent >= 95 ? ' high' : '')} width={size} height={size} viewBox={`0 0 ${size} ${size}`} aria-hidden="true">
      <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="currentColor" strokeOpacity={0.12} strokeWidth={2} />
      {percent !== null && <circle className="context-ring-arc" cx={size / 2} cy={size / 2} r={r} fill="none" strokeWidth={2} strokeLinecap="round"
        strokeDasharray={`${share * length} ${length}`} transform={`rotate(-90 ${size / 2} ${size / 2})`} />}
      <text x="50%" y="50%" dominantBaseline="central" textAnchor="middle" className="context-ring-text" fontSize={size > 32 ? 13 : 8.5}>{contextLabel(percent)}</text>
    </svg>
  );
}

function SessionInfoPopover({ info, close }: { info: SessionInfo; close: () => void }) {
  const { t } = useServices();
  const [shown, setShown] = useState(false);
  const ref = usePopover(close);
  return (
    <div ref={ref} className="composer-popover popover width-l session-info" data-testid="session-info" data-page-overlay="" role="dialog" aria-label={t('composer.sessionInfo.title')}>
      {/* M/SessionInfoViews.swift SessionInfoView: the mark, the title over the agent, the state at the right. */}
      <div className="session-info-header">
        <ProviderMark provider={info.provider} size={20} />
        <div className="session-info-heading"><strong title={info.title}>{info.title}</strong><span className="popover-quiet">{info.providerLabel}{info.beta && <> <BetaBadge /></>}</span></div>
        <span className="session-info-state"><span className={'status-dot tone-' + info.tone.toLowerCase()} />{info.status}</span>
      </div>
      <div className="popover-body">
        <section className="session-info-context">
          <span className="context-ring large"><ContextRing percent={info.contextPercent} size={44} /></span>
          <div><div className="session-info-context-title">{t('composer.sessionInfo.contextUsage')}</div><div className="popover-quiet">{info.context}</div></div>
        </section>
        <dl className="session-info-rows">
          {info.rows.map((row) => <div key={row.key} className={'session-info-row row-' + row.key}>{row.label && <dt>{row.label}</dt>}<dd>{row.value}</dd></div>)}
        </dl>
        <div className="session-info-divider" role="separator" />
        {info.tokenScope && <div className="session-info-scope">{info.tokenScope}</div>}
        {info.tokens.length > 0 && <dl className="session-info-rows">{info.tokens.map((row) => <div key={row.key} className="session-info-row token"><dt>{row.label}</dt><dd>{row.value}</dd></div>)}</dl>}
        {info.note && <div className="session-info-foot">{info.note}</div>}
        {info.cost && <dl className="session-info-rows"><div className="session-info-row"><dt>{info.cost.label}</dt><dd>{info.cost.value}</dd></div></dl>}
        {info.noUsage && <div className="popover-quiet">{t('composer.sessionInfo.noUsage')}</div>}
        {info.identifiers.length > 0 && (
          <div>
            <button type="button" className="session-info-disclosure" title={t('tooltip.sessionInfo.toggleIds')} aria-expanded={shown} onClick={() => setShown(!shown)}><Icon name={shown ? 'chevron-down' : 'chevron-right'} size={10} weight={3} />{t('composer.sessionInfo.sessionId')}</button>
            {shown && <dl className="session-info-rows">{info.identifiers.map((row) => <div key={row.label} className="session-info-row"><dt>{row.label}</dt><dd className="selectable">{row.value}</dd></div>)}</dl>}
          </div>
        )}
        {info.reported && <div className="session-info-foot" title={info.source ?? undefined}><div>{info.reported}</div>{info.received && <div>{info.received}</div>}</div>}
      </div>
    </div>
  );
}

/**
 * The Mighty row over the editor (M/SessionPaneView.swift composer, M/GuidedPanel.swift MightyStylePicker): the style chip — its
 * name in 10 medium, a source badge, a 7pt chevron on the subtle wash at radius 6 — and what the style is for in the tertiary ink.
 * The menu is the WinUI chip's own, read and chosen through the host.
 */
export const StyleRow = memo(function StyleRow({ paneId, style }: { paneId: string; style: { label: string; badge: string | null; hint: string; enabled: boolean } }) {
  const { bridge, t } = useServices();
  const [rows, setRows] = useState<MenuRow[] | null>(null);
  const close = useCallback(() => setRows(null), []);
  const ref = usePopover(close);
  usePageOverlay(rows !== null);
  const open = async () => { try { setRows(await bridge.call<MenuRow[]>('composerMenu', { paneId, menu: 'style' })); } catch { setRows(null); } };
  const choose = (path: number[]) => { setRows(null); void bridge.call('composerMenuChoose', { paneId, menu: 'style', path }).catch(() => {}); };
  return (
    <div className="composer-style-row" data-testid="composer-style-row">
      <button type="button" className="composer-style-chip" data-testid="composer-style" aria-haspopup="menu" aria-label={t('guidedPanel.stylesMenuAccessibility')} title={t('guidedPanel.stylesMenuHelp')}
        disabled={!style.enabled} onClick={() => void open()}>
        <span>{style.label}</span>{style.badge && <span className="composer-style-badge">{style.badge}</span>}<Icon name="chevron-down" size={7} weight={3} className="pill-chevron" />
      </button>
      <span className="composer-style-hint">{style.hint}</span>
      {rows && (
        <div ref={ref} className="composer-popover popover composer-menu" role="menu" data-menu="style" data-page-overlay="">
          <MenuList rows={rows} path={[]} choose={(path) => choose(path)} />
        </div>
      )}
    </div>
  );
});

/** The 실행 중 보내기 menu: 대기열 first, a separator, then 워크트리 · <agent> for each agent of the worktree menu (one that cannot run now
 * is off, its reason as the help); the one in effect is checked. */
export function busySendRows(agents: readonly WorktreeAgent[], current: string | null, t: Translate, compare = false, loop = false, mac = false): MenuRow[] {
  return [
    { kind: 'header', text: t('composer.busySend.title') },
    { kind: 'choice', text: t('composer.busySend.queue'), enabled: true, checked: current === null },
    { kind: 'separator' },
    ...agents.map((agent): MenuRow => ({
      kind: 'choice', text: t('composer.busySend.worktree', { agent: agent.label }), enabled: agent.enabled, checked: current === agent.agent, help: agent.detail,
    })),
    // MC-29: 비교 실행… after the agents, when the composer offers it.
    ...(compare ? [{ kind: 'separator' } as MenuRow, compareRow(t)] : []),
    // MC-119: ↻ 될 때까지 반복… after a separator, when loops are enabled.
    ...(loop ? [{ kind: 'separator' } as MenuRow, loopRow(t, mac)] : []),
  ];
}

/** MC-29: the 비교 실행… row of the send menus (the busy pill's and the idle send button's). */
export function compareRow(t: Translate): MenuRow {
  return { kind: 'action', text: t('compare.menu'), enabled: true, help: t('compare.menuHelp') };
}

/** MC-119: the ↻ 될 때까지 반복… row of the send menus, with its platform shortcut. */
export function loopRow(t: Translate, mac = false): MenuRow {
  return {
    kind: 'action',
    text: '↻ ' + t('loop.ui.sendMenu'),
    enabled: true,
    help: t('loop.ui.sendMenuHelp'),
    shortcut: mac ? '⌥⌘Enter' : 'Ctrl+Alt+Enter',
  };
}

/** MC-29: whether a path of `busySendRows(…, compare: true)` is its 비교 실행… row. */
export function isCompareChoice(agents: readonly WorktreeAgent[], index: number): boolean {
  return index === agents.length + 4;
}

/** MC-119: whether a path of `busySendRows(…, loop: true)` is its ↻ 될 때까지 반복… row. */
export function isLoopChoice(agents: readonly WorktreeAgent[], index: number, compare = false): boolean {
  return index === agents.length + (compare ? 6 : 4);
}

/** The agent of a 실행 중 보내기 row (`busySendRows`' path): null for 대기열, undefined for a header or separator. */
export function busySendChoice(agents: readonly WorktreeAgent[], index: number): string | null | undefined {
  if (index === 1) return null;
  return index >= 3 ? agents[index - 3]?.agent : undefined;
}

/**
 * The 실행 중 보내기 pill: what Enter does while the pane runs — queue the words (대기열) or run them now in a new worktree of the
 * chosen agent. Drawn only while the pane runs and offers a worktree; the choice is the pane's, kept by the host until changed.
 */
export const BusySendPill = memo(function BusySendPill({ paneId, agents, current, compact = false, split = false, onCompare, onLoop, mac = false }: {
  paneId: string; agents: readonly WorktreeAgent[]; current: string | null; compact?: boolean; split?: boolean; onCompare?: () => void; onLoop?: () => void; mac?: boolean;
}) {
  const { bridge, t } = useServices();
  const [open, setOpen] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const close = useCallback(() => setOpen(false), []);
  const ref = usePopover(close);
  usePageOverlay(open);
  if (agents.length === 0) return null;
  const chosen = agents.find((agent) => agent.agent === current) ?? null;
  const name = chosen ? t('composer.busySend.worktree', { agent: chosen.label }) : t('composer.busySend.queue');
  const choose = (path: number[]) => {
    const idx = path[0] ?? -1;
    if (onCompare && isCompareChoice(agents, idx)) { setOpen(false); onCompare(); return; }
    if (onLoop && isLoopChoice(agents, idx, !!onCompare)) { setOpen(false); onLoop(); return; }
    const agent = busySendChoice(agents, idx);
    setOpen(false);
    if (agent === undefined) return;
    setProblem(null);
    bridge.call('setBusySend', { paneId, agent }).catch((failure: unknown) => setProblem(failure instanceof Error ? failure.message : String(failure)));
  };
  return (
    <>
      <button type="button" className={(split ? 'composer-send-choose' : 'composer-pill') + ' composer-busy-send' + (compact && !split ? ' compact' : '') + (chosen ? ' on' : '')} data-pill="busySend" data-testid="composer-busy-send" aria-haspopup="menu"
        aria-label={t('composer.busySend.title') + ' · ' + name} title={t('composer.busySend.help') + '\n' + name} onClick={() => setOpen(!open)}>
        {chosen ? <span className="pill-glyph"><ProviderMark provider={chosen.agent} size={12} /></span> : <Icon name="list-plus" size={13} weight={1.75} className="pill-glyph" />}
        {!compact && !split && <span className="pill-text">{name}</span>}<Icon name="chevron-down" size={8} weight={3} className="pill-chevron" />
      </button>
      {problem && <span className="composer-pill-problem" role="alert">{problem}</span>}
      {open && (
        <div ref={ref} className="composer-popover popover composer-menu" role="menu" data-menu="busySend" data-page-overlay="">
          <MenuList rows={busySendRows(agents, chosen?.agent ?? null, t, !!onCompare, !!onLoop, mac)} path={[]} choose={(path) => choose(path)} />
        </div>
      )}
    </>
  );
});

/**
 * MC-29 / MC-119: the idle send button's menu (its right click): 비교 실행… and (when loops are enabled) ↻ 될 때까지 반복….
 */
export function SendMenu({ onCompare, onLoop, mac = false, onClose }: { onCompare?: () => void; onLoop?: () => void; mac?: boolean; onClose: () => void }) {
  const { t } = useServices();
  const ref = usePopover(onClose);
  usePageOverlay(true);
  const rows: MenuRow[] = [];
  const actions: Array<() => void> = [];
  if (onCompare) {
    rows.push(compareRow(t));
    actions.push(onCompare);
  }
  if (onCompare && onLoop) {
    rows.push({ kind: 'separator' });
    actions.push(() => {});
  }
  if (onLoop) {
    rows.push(loopRow(t, mac));
    actions.push(onLoop);
  }
  return (
    <div ref={ref} className="composer-popover popover composer-menu composer-send-menu" role="menu" data-menu="send" data-testid="composer-send-menu" data-page-overlay="">
      <MenuList rows={rows} path={[]} choose={(path) => { const idx = path[0] ?? -1; onClose(); actions[idx]?.(); }} />
    </div>
  );
}

/**
 * The composer's pills (spec §3 Menus): model, effort, permission, Codex Fast, the … pill (run settings; its context menu holds
 * the pane's actions) and the context ring (session info). Every list and every change is the host's; while the pane is busy
 * the pills are off, as in WinUI.
 */
const EMPTY_WORKTREE_AGENTS: readonly WorktreeAgent[] = [];

export const Toolbar = memo(function Toolbar({ paneId, pills, busy, showUsage, onUsageShown, resumed = false, worktreeAgents = EMPTY_WORKTREE_AGENTS, busySend = null }: { paneId: string; pills: Pills; busy: boolean; showUsage: boolean; onUsageShown: () => void; resumed?: boolean; worktreeAgents?: readonly WorktreeAgent[]; busySend?: string | null }) {
  const { bridge, t } = useServices();
  const offers = useOffers();
  const [open, setOpen] = useState<Open>(null);
  const [narrow, setNarrow] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const host = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(null), []);
  const menuRef = usePopover(close);
  usePageOverlay(open !== null);

  useEffect(() => {
    const element = host.current?.parentElement;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => setNarrow((entry?.contentRect.width ?? 1000) < narrowToolbar));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const fail = (failure: unknown) => setProblem(failure instanceof Error ? failure.message : String(failure));
  const openMenu = async (name: MenuName) => {
    setProblem(null);
    try { setOpen({ kind: 'menu', name, rows: await bridge.call<MenuRow[]>('composerMenu', { paneId, menu: name }) }); } catch (failure) { fail(failure); }
  };
  const openRunSettings = async () => {
    try { setOpen({ kind: 'runSettings', info: await bridge.call<RunSettingsInfo>('runSettings', { paneId }) }); } catch (failure) { fail(failure); }
  };
  const openSessionInfo = useCallback(async () => {
    try { setOpen({ kind: 'sessionInfo', info: await bridge.call<SessionInfo>('sessionInfo', { paneId }) }); } catch (failure) { fail(failure); }
  }, [bridge, paneId]);
  useEffect(() => {
    if (!showUsage) return;
    onUsageShown();
    void openSessionInfo();
  }, [showUsage, onUsageShown, openSessionInfo]);

  const choose = (name: MenuName) => (path: number[], row: MenuRow) => {
    setOpen(null);
    if (row.kind === 'runSettings') { void openRunSettings(); return; }
    void bridge.call('composerMenuChoose', { paneId, menu: name, path }).catch(fail);
  };

  // M/ComposerControls.swift ComposerPill: a glyph, the words and a small chevron on a white capsule; the accent while it is on.
  const pill = (name: MenuName, label: ReactNode, title: string, enabled = true, on = false) => (
    <button type="button" className={'composer-pill' + (on ? ' on' : '')} data-pill={name} title={title} aria-haspopup="menu" disabled={busy || !enabled || offers.off('composerMenu', name)} onClick={() => void openMenu(name)}>
      {label}<Icon name="chevron-down" size={8} weight={3} className="pill-chevron" />
    </button>
  );
  const contextTip = pills.contextPercent === null ? t('tooltip.composer.contextUnavailable') : t('tooltip.composer.contextRing', { percent: contextLabel(pills.contextPercent) });
  const glyph = (name: IconName) => <Icon name={name} size={13} weight={1.75} className="pill-glyph" />;

  return (
    <div ref={host} className="composer-pills">
      {offers.has('composerMenu', 'model') && pill('model', <><span className="pill-glyph"><ProviderMark provider={pills.provider} size={12} /></span><span className="pill-text">{pills.model}</span></>, pills.modelTip)}
      {!narrow && pills.showsEffort && pill('effort', <>{glyph('brain')}<span className="pill-text">{pills.effort}</span></>, pills.effortTip, pills.effortEnabled)}
      {!narrow && offers.has('composerMenu', 'permission') && pill('permission', <>{glyph(pills.unlocked ? 'lock-open' : 'shield-half')}<span className="pill-text">{pills.permission}</span></>, pills.permissionHelp, true, pills.unlocked)}
      {!narrow && pills.showsFast && (
        <button type="button" className={'composer-pill' + (pills.fast ? ' on' : '')} aria-pressed={pills.fast} title={t('composer.fast.tooltip')} disabled={busy || !pills.fastEnabled} onClick={() => void bridge.call('toggleFast', { paneId }).catch(fail)}>
          <Icon name="zap" size={13} weight={1.75} className="pill-glyph" fill={pills.fast} /><span className="pill-text">Fast</span>
        </button>
      )}
      {narrow && offers.has('composerMenu', 'options') ? (
        <button type="button" className={'composer-pill compact' + (pills.unlocked || pills.fast ? ' on' : '')} data-pill="options" aria-haspopup="menu" disabled={busy || offers.off('composerMenu', 'options')}
          title={t('composer.effort.label') + ' · ' + t('composer.label.permission') + ' · ' + t('settings.run.title')} onClick={() => void openMenu('options')}><Icon name="sliders-horizontal" size={13} weight={1.75} /></button>
      ) : offers.has('runSettings') && (
        <button type="button" className={'composer-pill compact' + (pills.moreOn ? ' on' : '')} data-pill="more" aria-label={t('composer.more')} title={t('tooltip.composer.more')} onClick={() => void openRunSettings()} onContextMenu={(event) => { event.preventDefault(); void openMenu('actions'); }}><Icon name="ellipsis" size={14} weight={2.4} /></button>
      )}
      <span className="composer-pills-end">
        {resumed && <span className="composer-resume" title={t('composer.resume.help')} aria-label={t('composer.resume.name')}><Icon name="split" size={13} weight={1.75} /></span>}
        {offers.has('sessionInfo') ? (
          <button type="button" className="context-ring" data-testid="context-ring" aria-label={t('composer.sessionInfo.title') + ' · ' + contextLabel(pills.contextPercent)} title={contextTip} data-high={pills.contextPercent !== null && pills.contextPercent >= 95 ? '' : undefined} onClick={() => void openSessionInfo()}>
            <ContextRing percent={pills.contextPercent} size={24} />
          </button>
        ) : (
          <span className="context-ring" role="img" aria-label={contextTip} title={contextTip}><ContextRing percent={pills.contextPercent} size={24} /></span>
        )}
      </span>
      {problem && <span className="composer-pill-problem" role="alert">{problem}</span>}
      {open?.kind === 'menu' && (
        <div ref={menuRef} className="composer-popover popover composer-menu" role="menu" data-menu={open.name} data-page-overlay="">
          <MenuList rows={open.rows} path={[]} choose={choose(open.name)} />
        </div>
      )}
      {open?.kind === 'runSettings' && <RunSettingsPopover paneId={paneId} info={open.info} busy={busy} close={close} />}
      {open?.kind === 'sessionInfo' && <SessionInfoPopover info={open.info} close={close} />}
    </div>
  );
});
