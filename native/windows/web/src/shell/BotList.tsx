// The sidebar's 봇 tab, apart from the sidebar so the web client draws the same list (MC-522).
import { memo, useCallback, useEffect, useMemo, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { useOffers } from '../app/offers';
import { startVisibleInterval } from '../app/visibility';
import { ProviderMark } from '../conversation/ProviderMark';
import { Icon } from '../icons/Icon';
import { useLoopLines } from '../loops/useLoopLines';
import { openBotHome } from './BotHome';
import { keepPref, keptPref } from './botListPrefs';
import { openBotMemory } from './botMemoryRules';
import { closeBotBoard, openBotBoard, openBotWizard, openQuickBot, showBotInList } from './botOpen';
import { botKind, botMatches, botState, groupByKind, groupByState, soonestRun, statusLine, switchSidebarTab, watchWords, type BotKind, type BotState } from './botTab';
import { naturalWhen, scheduleWords } from './botTime';
import { useChoosePane } from './choosePane';
import { StatusGlyph, useCall, useMenu, usePaneInfo, type MenuItem } from './parts';
import { openReportBox } from './ReportBox';
import { clockOf, statusMarks } from './reportRules';
import type { PaneInfo, SidebarBot, SidebarWorkspace } from './types';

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
  const value = keptPref(key);
  return values.includes(value as T) ? value as T : fallback;
}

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
  const offers = useOffers();
  // MC-108: the workspace a double click selects: a workspace bot's, else the first an independent bot watches.
  const home = offers.has('selectWorkspace') ? bot.workspaceId ?? bot.watches?.find((w) => w.workspaceId)?.workspaceId : undefined;
  const watching = watchWords(bot);
  // Each with the host method it ends in, so a page that may not call it leaves it out (MC-522).
  const choices: [string, MenuItem][] = [
    ['botQuickSend', { label: t('bot.quick.title'), action: () => openQuickBot(bot.id) }],
    // MC-144: what it waits for, what comes next, its last runs.
    ['botHome', { label: t('botHome.menu'), action: () => openBotHome(bot.id) }],
    ['paneBot', { label: t('bot.menu.edit'), action: () => call('paneBot', { paneId: bot.id }) }],
    // MC-184: its notes, the shared USER.md, the tidy and the search.
    ['botMemoryState', { label: t('bot.memory.menu'), action: () => openBotMemory(bot.id) }],
    // MC-177: duplicate this bot or export as a shareable `.mightybot.json` recipe.
    ['botCopy', { label: t('bot.menu.copy'), action: () => onCopyBot(bot.id) }],
    ['botExportRecipe', { label: t('bot.menu.exportRecipe'), action: () => onExportRecipe(bot.id) }],
    // MC-64: 재우기 / 깨우기.
    ['botSleep', { label: t(bot.asleep ? 'bot.menu.wake' : 'bot.menu.sleep'), action: () => call('botSleep', { paneId: bot.id, asleep: !bot.asleep }) }],
    ...(home ? [['selectWorkspace', { label: t('bot.menu.showWorkspace'), action: () => onShowWorkspace(home) }] as [string, MenuItem]] : []),
    // MC-108: a workspace bot made an independent one, working on in its workspace's folder.
    ...(bot.workspaceId ? [['botMakeIndependent', { label: t('bot.menu.makeIndependent'), action: () => call('botMakeIndependent', { paneId: bot.id }) }] as [string, MenuItem]] : []),
    // MC-73: its reports in the report box.
    ['botReports', { label: t('bot.report.menu'), action: () => openReportBox(bot.handle) }],
    ['closeSession', { label: t('menu.closePane'), action: () => call('closeSession', { id: bot.id }) }],
  ];
  const items = choices.filter(([method]) => offers.has(method, bot.id)).map(([method, item]) => (offers.off(method, bot.id) ? { ...item, disabled: true } : item));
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
        aria-current={active ? 'true' : undefined}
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

/** MC-577: 봇 현황's row over the list: the approvals waiting, else when the next bot starts by itself. */
function BoardEntry({ bots, open }: { bots: readonly SidebarBot[]; open: boolean }) {
  const { t } = useServices();
  const approvals = useStoreSelector((state) => state.shell?.automationApprovals ?? 0);
  const next = naturalWhen(soonestRun(bots), t);
  const waiting = t('automation.approvals.title');
  return (
    <button type="button" className={'sidebar-entry board-entry' + (open ? ' selected' : '')} title={t('botBoard.open.help')} aria-pressed={open} data-testid="sidebar-bot-board"
      onClick={open ? closeBotBoard : openBotBoard}>
      <span className="sidebar-entry-tile board-tile" aria-hidden="true"><Icon name="workflow" size={12} weight={2.6} /></span>
      <span className="sidebar-entry-title">{t('botBoard.title')}</span>
      {approvals > 0
        ? <span className="sidebar-review-count answers" title={waiting} aria-label={`${waiting} ${approvals}`} data-testid="sidebar-bot-board-approvals">{approvals}</span>
        : next && <span className="sidebar-entry-next" title={t('bot.sidebar.nextRun', { at: next })}>{next}</span>}
    </button>
  );
}

/**
 * MC-68: the 봇 tab: every bot (MC-89), grouped by kind (MC-88: 독립 봇 over 워크스페이스 봇) or by state (needs you, working, idle, asleep),
 * each row its name, where it works and one line saying what it is doing; a click selects its pane, a double click its workspace, the
 * row's menu opens its settings or puts it to sleep. `focus` is a bot a pane row's `@name` asked for: brought into view and flashed.
 */
export const BotTab = memo(function BotTab({ bots, activeId, board = false, search, workspaces, focus, onFocused }: {
  bots: readonly SidebarBot[]; activeId: string | undefined;
  /** 봇 현황 has the window's centre. */
  board?: boolean;
  search: string; workspaces: readonly SidebarWorkspace[];
  focus: string | undefined; onFocused: () => void;
}) {
  const { t, bridge } = useServices();
  const panes = usePaneInfo();
  const call = useCall();
  const menu = useMenu();
  const choose = useChoosePane();
  const offers = useOffers();
  const imports = offers.has('botImportRecipeFile');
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
        showBotInList(answer.paneId);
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
    keepPref(botGroupingKey, next);
  };
  const [closed, setClosed] = useState<string[]>(() => {
    try { return JSON.parse(keptPref(botCategoriesClosedKey) ?? '[]') as string[]; } catch { return []; }
  });
  const toggleGroup = (key: string) => {
    const next = closed.includes(key) ? closed.filter((k) => k !== key) : [...closed, key];
    setClosed(next);
    keepPref(botCategoriesClosedKey, JSON.stringify(next));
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
    // MC-177: import a `.mightybot.json` recipe (always goes through the approval sheet).
    ...(imports ? [{ separator: true }, { label: t('bot.recipe.import'), action: importRecipeFile }] : []),
    // MC-144: 모두 멈춤.
    ...(!offers.has('botsPause') ? [] : [{ separator: true }]),
    ...(!offers.has('botsPause') ? [] : paused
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
      onDragOver={!imports ? undefined : (event) => {
        if ((event.target as Element).closest('[data-testid="sidebar-bot"]') && event.dataTransfer.types.includes('text/uri-list')) event.preventDefault();
        if (event.dataTransfer.types.includes('Files')) {
          event.preventDefault();
          setRecipeDropping(true);
        }
      }}
      onDragLeave={() => setRecipeDropping(false)}
      onDrop={!imports ? undefined : (event) => {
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
      {offers.has('botBoard') && <BoardEntry bots={bots} open={board} />}
      {/* MC-71: 봇 추가 opens the new-bot wizard, over the list. */}
      {offers.has('botWizard') && (
        <button type="button" className="sidebar-list-add" title={t('bot.sidebar.add')} data-testid="sidebar-add-bot" onClick={openBotWizard}>
          <Icon name="plus" size={13} />{t('bot.sidebar.add')}
        </button>
      )}
      {recipeNote && (
        <div className="sidebar-paused" role="status" data-testid="sidebar-recipe-note">
          <span>{recipeNote}</span>
        </div>
      )}
      {paused && (
        <div className="sidebar-paused" role="status" data-testid="sidebar-bots-paused">
          <span className="tone-dot dot-wait" aria-hidden="true" />
          <span>{t('automation.paused.banner')}</span>
          {offers.has('botsPause') && <button type="button" className="btn" data-testid="sidebar-bots-resume" onClick={() => call('botsPause', { on: false })}>{t('automation.paused.resume')}</button>}
        </div>
      )}
      <div className="sidebar-section sidebar-bots-header">
        <span className="sidebar-section-title">{t('bot.sidebar.allPanesTitle')}</span>
        <span className="sidebar-section-count">{shown.length}</span>
        <span className="spacer" />
        {/* MC-73: the report box, with how many reports wait unread. */}
        {offers.has('botReports') && (
          <button type="button" className="sidebar-report-button" title={t('bot.report.title')} data-testid="sidebar-reports" onClick={() => openReportBox()}>
            <Icon name="list-checks" size={11} />{t('bot.report.button')}
            {reportsUnread > 0 && <span className="report-box-count">{reportsUnread}</span>}
          </button>
        )}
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
          {offers.has('botWizard') && <button type="button" className="sidebar-open-folder" onClick={openBotWizard}><Icon name="plus" size={14} />{t('bot.sidebar.add')}</button>}
        </div>
      )}
    </div>
  );
});
