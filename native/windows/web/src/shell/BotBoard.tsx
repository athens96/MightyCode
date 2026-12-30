// MC-577: 봇 현황: a page in the window's centre, opened from the 봇 tab's first row. Every schedule and trigger of this computer on one
// row each, read as 조건 → 봇 → 하는 일 → 결과, by what starts them or by bot; a row opens into its four steps and what a person does
// there. Over them what needs the person (a bot that is gone, an approval, 모두 멈춤) and today's runs on the day's line; under them
// the bots that work only when called and the kinds not used yet. The host's bot_board.rs makes the model and does what is asked.
import { useCallback, useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { startVisibleInterval } from '../app/visibility';
import { Icon, type IconName } from '../icons/Icon';
import {
  afterWords, botsToAsk, byBot, byKind, calledBots, dayPart, doNote, doWords, filterWords, headWords, historyWords, isBoard, kindName, legend, missing, pastBudget,
  promptWords, runTold, spentToday, standing, stripPoints, unusedKinds, whenDetail, whenTitle, whoWords,
  type BoardBot, type BoardGroup, type BoardJob, type BoardKind, type BoardModel, type BoardSection,
} from './botBoardRules';
import { openBotHome } from './BotHome';
import { keepPref, keptPref } from './botListPrefs';
import { openBotWizard } from './botOpen';
import { botNow } from './botTime';
import { SidebarToggle, StatusGlyph, useMenu, type MenuItem } from './parts';
import { openApprovals } from './ReportBox';
import './botBoard.css';

const groupingKey = 'mighty.botBoard.grouping';
/** The approvals answered right here; the rest are in the 알림 함. */
const shownApprovals = 3;
const groupIcons: Record<BoardGroup, IconName> = { time: 'clock', notice: 'zap', watch: 'eye', folder: 'folder', chain: 'share-2' };
type Grouping = 'kind' | 'bot';

export interface BotBoardActions {
  onRun: (key: string) => void;
  onTurn: (key: string, on: boolean) => void;
  onEdit: (key: string) => void;
  /** 다른 봇에 맡기기: the bots under the button. */
  onGive: (key: string, under: Element) => void;
  onRemove: (key: string) => void;
  onDecide: (id: string, run: boolean) => void;
  onApprovals: () => void;
  onResume: () => void;
  onWake: () => void;
  /** 조건 추가 (of a kind): which bot, under the button. */
  onAdd: (under: Element, kind?: BoardKind) => void;
  onBot: (pane: string) => void;
}

const Dot = ({ dot, title }: { dot: string; title?: string }) => (
  <span className={'tone-dot ' + dot} title={title} role={title ? 'img' : undefined} aria-label={title} aria-hidden={title ? undefined : true} />
);

/** What needs the person, a line each. */
function Notices({ board, note, busy, actions }: { board: BoardModel; note: string | null; busy: string | null; actions: BotBoardActions }) {
  const { t } = useServices();
  // 조건 지우기 asks once, in its own line.
  const [removing, setRemoving] = useState<string | null>(null);
  const gone = board.jobs.filter((job) => job.enabled && job.own && missing(job));
  const more = board.approvals.length - shownApprovals;
  const lines: ReactNode[] = [];
  if (note) lines.push(<div key="note" className="bot-board-notice" role="status" data-testid="bot-board-note"><span className="grow">{note}</span></div>);
  if (board.paused) {
    lines.push(
      <div key="paused" className="bot-board-notice wait" data-testid="bot-board-paused">
        <Icon name="hand" size={15} /><span className="grow">{t('automation.paused.banner')}</span>
        <button type="button" className="btn" disabled={busy === 'pause'} onClick={actions.onResume}>{t('automation.paused.resume')}</button>
      </div>,
    );
  }
  for (const job of gone) {
    lines.push(
      <div key={job.key} className="bot-board-notice wait" data-testid="bot-board-gone">
        <Icon name="triangle-alert" size={15} />
        <span className="grow">{removing === job.key ? t('botBoard.gone.confirm', { name: job.name }) : (
          <><b>{t('botBoard.gone.title', { handle: job.target.kind === 'bot' ? job.target.handle : '' })}</b> <span className="quiet">{t('botBoard.gone.what', { when: whenTitle(job, t) })}</span></>
        )}</span>
        {removing === job.key ? (
          <span className="bot-board-does">
            <button type="button" className="btn danger" disabled={busy === job.key} data-testid="bot-board-remove-yes" onClick={() => { setRemoving(null); actions.onRemove(job.key); }}>{t('botBoard.gone.remove')}</button>
            <button type="button" className="btn" onClick={() => setRemoving(null)}>{t('common.cancel')}</button>
          </span>
        ) : (
          <span className="bot-board-does">
            <button type="button" className="btn" disabled={busy === job.key || board.bots.length === 0} data-testid="bot-board-give" onClick={(event) => actions.onGive(job.key, event.currentTarget)}>{t('botBoard.gone.give')}</button>
            <button type="button" className="btn" disabled={busy === job.key} data-testid="bot-board-remove" onClick={() => setRemoving(job.key)}>{t('botBoard.gone.remove')}</button>
          </span>
        )}
      </div>,
    );
  }
  for (const a of board.approvals.slice(0, shownApprovals)) {
    lines.push(
      <div key={a.id} className="bot-board-notice wait" data-testid="bot-board-approval">
        <Icon name="hand" size={15} />
        <span className="grow"><b>{t('botBoard.approval.title', { name: a.name })}</b> <span className="quiet">{[a.title, a.what].filter(Boolean).join(' → ')}</span></span>
        <span className="bot-board-does">
          <button type="button" className="btn primary" disabled={busy === a.id || board.paused} onClick={() => actions.onDecide(a.id, true)}>{t('automation.approvals.run')}</button>
          <button type="button" className="btn" disabled={busy === a.id} onClick={() => actions.onDecide(a.id, false)}>{t('automation.approvals.skip')}</button>
        </span>
      </div>,
    );
  }
  if (more > 0) lines.push(<div key="more" className="bot-board-notice"><button type="button" className="link-button" data-testid="bot-board-approvals" onClick={actions.onApprovals}>{t('botBoard.approval.more', { count: more })}</button></div>);
  if (board.wake.supported && !board.wake.on && board.jobs.some((job) => job.enabled)) {
    lines.push(
      <div key="wake" className="bot-board-notice" data-testid="bot-board-wake">
        <Icon name="moon" size={15} />
        <span className="grow">{t('botBoard.wake.notice')} <span className="quiet">{t('botBoard.wake.later')}</span></span>
        <button type="button" className="btn" disabled={busy === 'wake'} title={t('automation.wake.description')} onClick={actions.onWake}>{t('botBoard.wake.turnOn')}</button>
      </div>,
    );
  }
  return lines.length > 0 ? <div className="bot-board-panel">{lines}</div> : null;
}

const hours = [0, 3, 6, 9, 12, 15, 18, 21, 24] as const;

/** Today: when each ran and how it went, and what is still to come. */
function Today({ board, now, onOpen }: { board: BoardModel; now: Date; onOpen: (key: string) => void }) {
  const { t } = useServices();
  const points = useMemo(() => stripPoints(board, t, now), [board, t, now]);
  if (points.length === 0) return null;
  const at = `${dayPart(now)}%`;
  const time = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
  return (
    <div className="bot-board-panel bot-board-today" data-testid="bot-board-today">
      <div className="bot-board-today-head">
        <b>{t('botBoard.today')}</b>
        <span className="bot-board-legend">{legend(points).map((one) => <span key={one.dot + one.words}><Dot dot={one.dot} />{one.words}</span>)}</span>
      </div>
      <div className="bot-board-day">
        <div className="rail" /><div className="rail past" style={{ width: at }} />
        <div className="now" style={{ insetInlineStart: at }} /><span className={'now-words' + (dayPart(now) > 94 ? ' last' : dayPart(now) < 6 ? ' first' : '')} style={{ insetInlineStart: at }}>{t('botBoard.today.now', { time })}</span>
        {/* The rows say the same in words, so the keyboard goes to them. */}
        {points.map((point) => (
          <button key={point.id} type="button" tabIndex={-1} className={'bot-board-point ' + point.dot} style={{ insetInlineStart: `calc(${point.at}% + ${point.shift * 9}px)` }}
            title={point.title} aria-label={point.title} onClick={() => onOpen(point.job)} />
        ))}
        {hours.map((hour) => <span key={hour} className={'hour' + (hour % 6 ? ' minor' : '')} style={{ insetInlineStart: `${(hour / 24) * 100}%` }}>{t('bot.wizard.time.hour', { hour })}</span>)}
      </div>
    </div>
  );
}

function Step({ title, children }: { title: string; children: ReactNode }) {
  return <div className="bot-board-step"><h4>{title}</h4>{children}</div>;
}

/** One job: its row, and opened its four steps, its last runs and what a person does with it. */
function JobRow({ job, board, now, open, onToggle, busy, actions }: { job: BoardJob; board: BoardModel; now: Date; open: boolean; onToggle: (key: string) => void; busy: string | null; actions: BotBoardActions }) {
  const { t } = useServices();
  const at = standing(job, board, t, now);
  const target = job.target;
  const bot = target.kind === 'bot' ? board.bots.find((b) => b.pane === target.pane) : undefined;
  const title = whenTitle(job, t);
  const note = doNote(job, t);
  const what = doWords(job, t);
  const filters = filterWords(job, board.wake, t);
  const spent = bot ? spentToday(bot, t) : '';
  const id = useId();
  return (
    <div className={'bot-board-row' + (job.enabled ? '' : ' off') + (open ? ' open' : '')} data-testid="bot-board-row" data-job={job.key}>
      <div className="bot-board-line" onClick={() => onToggle(job.key)}>
        <button type="button" role="switch" aria-checked={job.enabled} aria-label={job.name} className="bot-board-switch" disabled={!job.own || busy === job.key}
          title={job.own ? t(job.enabled ? 'botHome.on' : 'botHome.off') : t('botBoard.file')} data-testid="bot-board-switch"
          onClick={(event) => { event.stopPropagation(); actions.onTurn(job.key, !job.enabled); }} />
        {/* The row's own button: a click anywhere on the line does the same. */}
        <button type="button" className="bot-board-when" aria-expanded={open} aria-controls={open ? id : undefined} data-testid="bot-board-open">
          <b>{title}</b><small>{whenDetail(job, t)}</small>
        </button>
        <Icon name="arrow-right" size={13} className="arrow" />
        <span className={'bot-board-who' + (missing(job) ? ' gone' : '')}>{whoWords(job.target, t)}</span>
        <Icon name="arrow-right" size={13} className="arrow second" />
        <span className="bot-board-what"><span title={what}>{what}</span>{note && <small>{note}</small>}</span>
        <span className={'bot-board-result' + (at.bad ? ' bad' : '')} data-testid="bot-board-result">
          <span className="state" title={at.words}>{at.running ? <StatusGlyph tone="run" size={12} /> : <Dot dot={at.dot} />}<span>{at.words}</span></span>
          {at.sub && <small>{at.sub}</small>}
        </span>
        <Icon name="chevron-right" size={14} className="chevron" />
      </div>
      {open && (
        <div className="bot-board-how" id={id} data-testid="bot-board-how">
          <div className="bot-board-steps">
            <Step title={t('botBoard.step.when')}><p>{title}</p><p className="quiet">{[kindName(job.kind, t), whenDetail(job, t)].join(' · ')}</p></Step>
            <Step title={t('botBoard.step.filter')}>{filters.length > 0 ? filters.map((words) => <p key={words}>{words}</p>) : <p className="quiet">{t('botBoard.filter.none')}</p>}</Step>
            <Step title={t('botBoard.step.do')}>
              <p>{[whoWords(job.target, t), job.do === 'ask' ? '' : what].filter(Boolean).join(': ')}</p>
              {note && <p className="quiet">{note}</p>}
              {job.prompt && <p className="bot-board-prompt">{promptWords(job.prompt)}</p>}
            </Step>
            <Step title={t('botBoard.step.after')}>{afterWords(job, board, t).map((words) => <p key={words}>{words}</p>)}</Step>
          </div>
          <div className="bot-board-foot">
            {job.runs.length > 0 && <span className="bot-board-history" aria-hidden="true">{[...job.runs].reverse().map((run) => <Dot key={run.id} dot={runTold(run, t).dot} />)}</span>}
            <span>{historyWords(job.runs, t)}</span>
            {bot && spent && <span className={pastBudget(bot) ? 'over' : ''}>{`@${bot.handle} ${spent}${pastBudget(bot) ? ` · ${t('botHome.overBudget')}` : ''}`}</span>}
            <span className="bot-board-does">
              {!job.own && <span className="bot-board-file" title={t('botBoard.file')}>{t('automation.jobs.readOnly')}</span>}
              <button type="button" className="btn" disabled={!job.runnable || board.paused || missing(job) || busy === job.key} title={t('botHome.runNow.help')} data-testid="bot-board-run" onClick={() => actions.onRun(job.key)}>
                <Icon name="play" size={12} />{t('automation.jobs.runNow')}
              </button>
              {job.own && <button type="button" className="btn" data-testid="bot-board-edit" onClick={() => actions.onEdit(job.key)}><Icon name="sliders-horizontal" size={12} />{t('botBoard.edit')}</button>}
              {bot && <button type="button" className="btn" data-testid="bot-board-home" onClick={() => actions.onBot(bot.pane)}>{t('botHome.menu')}</button>}
            </span>
          </div>
        </div>
      )}
    </div>
  );
}

function SectionHead({ icon, title, note, gone }: { icon: IconName; title: string; note: string; gone?: boolean }) {
  return <div className="bot-board-kind"><Icon name={icon} size={15} /><h2 className={gone ? 'gone' : ''}>{title}</h2><span className="quiet">{note}</span></div>;
}

/** Bots by name, each opening its 봇 홈. */
function BotChips({ icon, title, note, bots, testId, onBot }: { icon: IconName; title: string; note: string; bots: readonly BoardBot[]; testId: string; onBot: (pane: string) => void }) {
  const { t } = useServices();
  if (bots.length === 0) return null;
  return (
    <section data-testid={testId}>
      <SectionHead icon={icon} title={title} note={[note, t('botBoard.items', { count: bots.length })].join(' · ')} />
      <div className="bot-board-rows bot-board-chips">
        {bots.map((bot) => (
          <button key={bot.pane} type="button" className="bot-board-chip" title={t('botHome.title', { handle: bot.handle })} onClick={() => onBot(bot.pane)}>
            {bot.asleep && <Icon name="moon" size={11} />}@{bot.handle}
          </button>
        ))}
      </div>
    </section>
  );
}

/** The page's contents. `open`: the opened rows (null: the first one, before the person opened or closed any). */
export function BotBoardView({ board, now, grouping, onGrouping, open, onOpen, busy, note, loopBots, actions }: {
  board: BoardModel; now: Date; grouping: Grouping; onGrouping: (grouping: Grouping) => void; open: ReadonlySet<string> | null; onOpen: (open: ReadonlySet<string>) => void;
  busy: string | null; note: string | null;
  loopBots: ReadonlySet<string>; actions: BotBoardActions;
}) {
  const { t } = useServices();
  const sections: BoardSection[] = useMemo(() => (grouping === 'kind' ? byKind(board, t) : byBot(board, t)), [board, grouping, t]);
  const { called, loops } = useMemo(() => calledBots(board, loopBots), [board, loopBots]);
  const unused = unusedKinds(board.jobs);
  const first = sections[0]?.jobs[0]?.key;
  const opened = open ?? new Set(first ? [first] : []);
  const toggle = (key: string) => {
    const next = new Set(opened);
    if (!next.delete(key)) next.add(key);
    onOpen(next);
  };
  /** A dot of the day's line: its job's row, opened and brought into view. */
  const show = (key: string) => {
    onOpen(new Set([...opened, key]));
    window.requestAnimationFrame(() => document.querySelector(`.bot-board-row[data-job="${CSS.escape(key)}"]`)?.scrollIntoView({ block: 'nearest', behavior: 'smooth' }));
  };
  return (
    <div className="dashboard bot-board" data-testid="bot-board">
      <div className="bot-board-heading">
        <SidebarToggle />
        <div className="bot-board-title"><h1 className="dashboard-title">{t('botBoard.title')}</h1><div className="dashboard-subtitle" data-testid="bot-board-summary">{headWords(board, t, now)}</div></div>
        <div className="bot-board-does">
          <span className="mighty-switch" role="group" aria-label={t('botBoard.group.label')}>
            <button type="button" className={grouping === 'kind' ? 'on' : ''} aria-pressed={grouping === 'kind'} data-testid="bot-board-by-kind" onClick={() => onGrouping('kind')}>{t('botBoard.group.kind')}</button>
            <button type="button" className={grouping === 'bot' ? 'on' : ''} aria-pressed={grouping === 'bot'} data-testid="bot-board-by-bot" onClick={() => onGrouping('bot')}>{t('botBoard.group.bot')}</button>
          </span>
          <button type="button" className="btn primary" data-testid="bot-board-add" onClick={(event) => actions.onAdd(event.currentTarget)}><Icon name="plus" size={13} />{t('botBoard.add')}</button>
        </div>
      </div>
      <Notices board={board} note={note} busy={busy} actions={actions} />
      <Today board={board} now={now} onOpen={show} />
      {board.jobs.length === 0 && <p className="bot-board-empty" data-testid="bot-board-empty">{t('botBoard.empty')}</p>}
      {sections.map((section) => (
        <section key={section.key} data-testid="bot-board-section" data-section={section.key}>
          <SectionHead icon={section.group ? groupIcons[section.group] : 'bot'} title={section.title} note={section.note} gone={section.gone} />
          <div className="bot-board-rows">
            {section.jobs.map((job) => (
              <JobRow key={job.key} job={job} board={board} now={now} busy={busy} actions={actions} open={opened.has(job.key)} onToggle={toggle} />
            ))}
          </div>
        </section>
      ))}
      <BotChips icon="message-square" title={t('botBoard.kind.called')} note={t('botBoard.kind.calledNote')} bots={called} testId="bot-board-called" onBot={actions.onBot} />
      <BotChips icon="refresh-cw" title={t('botBoard.kind.loops')} note={t('botBoard.kind.loopsNote')} bots={loops} testId="bot-board-loops" onBot={actions.onBot} />
      {unused.length > 0 && (
        <div className="bot-board-unused" data-testid="bot-board-unused">
          <span>{t('botBoard.unused')}</span>
          {unused.map((kind) => (
            <button key={kind} type="button" className="bot-board-chip" onClick={(event) => actions.onAdd(event.currentTarget, kind)}><Icon name="plus" size={11} />{kindName(kind, t)}</button>
          ))}
        </div>
      )}
    </div>
  );
}

/** The page in the window: reads the board, again whenever something on it may have moved, and asks the host for what is done there. */
export function BotBoard() {
  const { t, bridge } = useServices();
  const menu = useMenu();
  const [board, setBoard] = useState<BoardModel | null>(null);
  const [failed, setFailed] = useState(false);
  const [now, setNow] = useState(botNow);
  const [note, setNote] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [open, setOpen] = useState<ReadonlySet<string> | null>(null);
  const [grouping, setGrouping] = useState<Grouping>(() => (keptPref(groupingKey) === 'bot' ? 'bot' : 'kind'));
  const events = useStoreSelector((state) => state.shell?.eventInboxVersion ?? 0);
  const approvals = useStoreSelector((state) => state.shell?.automationApprovals ?? 0);
  const paused = useStoreSelector((state) => state.shell?.automationPaused ?? false);
  // A form opened from here (고치기, 조건 추가) changes a job as it closes.
  const dialogs = useStoreSelector((state) => state.dialogs.length);
  const bots = useStoreSelector((state) => (state.shell?.bots ?? []).map((b) => [b.id, b.handle, b.asleep ? 1 : 0, b.jobs ?? 0, b.nextRun ?? '', b.report?.id ?? ''].join('\t')).join('\n'));
  const tones = useStoreSelector((state) => {
    const working = new Set((state.shell?.bots ?? []).filter((b) => (b.jobs ?? 0) > 0).map((b) => b.id));
    return (state.shell?.panes ?? []).filter((p) => working.has(p.id)).map((p) => p.tone).join(' ');
  });
  const loopKey = useStoreSelector((state) => state.loops.loops.filter((loop) => loop.bot).map((loop) => loop.paneId).sort().join('\n'));
  const loopBots = useMemo(() => new Set(loopKey ? loopKey.split('\n') : []), [loopKey]);
  const asked = useRef(0);
  const load = useCallback(() => {
    const mine = ++asked.current;
    bridge.call<unknown>('botBoard').then((value) => {
      if (mine !== asked.current) return;
      setFailed(!isBoard(value));
      if (isBoard(value)) { setBoard(value); setNow(botNow()); }
    }, () => { if (mine === asked.current) setFailed(true); });
  }, [bridge]);
  useEffect(load, [load, events, approvals, paused, dialogs, bots, tones]);
  useEffect(() => startVisibleInterval(60_000, load, { immediate: false, runOnResume: true }), [load]);
  useEffect(() => () => { asked.current = -1; }, []);
  useEffect(() => {
    if (!note) return;
    const timer = window.setTimeout(() => setNote(null), 8000);
    return () => window.clearTimeout(timer);
  }, [note]);
  if (!board) {
    return (
      <div className="dashboard bot-board" data-testid="bot-board">
        <div className="bot-board-heading"><SidebarToggle /><div className="bot-board-title"><h1 className="dashboard-title">{t('botBoard.title')}</h1></div></div>
        {failed && <div className="bot-board-panel"><div className="bot-board-notice" role="alert"><span className="grow">{t('botBoard.unread')}</span><button type="button" className="btn" onClick={load}>{t('botThread.retry')}</button></div></div>}
      </div>
    );
  }
  const ask = (id: string, method: string, args: Record<string, unknown>) => {
    setBusy(id);
    void bridge.call<{ error?: string; note?: string | null } | null>(method, args)
      .then((answer) => setNote(answer?.error ?? answer?.note ?? null), () => setNote(t('automation.retry.gone')))
      .finally(() => { setBusy(null); load(); });
  };
  /** The bots, each doing `pick` with itself. */
  const botItems = (pick: (bot: BoardBot) => void): MenuItem[] => botsToAsk(board, loopBots)
    .map((bot) => ({ label: '@' + bot.handle, icon: <Icon name="bot" size={12} />, action: () => pick(bot) }));
  return (
    <BotBoardView board={board} now={now} grouping={grouping} open={open} onOpen={setOpen} busy={busy} note={note} loopBots={loopBots}
      onGrouping={(next) => { setGrouping(next); keepPref(groupingKey, next); }}
      actions={{
        onRun: (key) => ask(key, 'botBoardRun', { key }),
        onTurn: (key, on) => ask(key, 'botBoardTurn', { key, on }),
        onEdit: (key) => ask(key, 'botBoardEdit', { key }),
        onGive: (key, under) => menu.under(under, botItems((bot) => ask(key, 'botBoardGive', { key, paneId: bot.pane }))),
        onRemove: (key) => ask(key, 'botBoardRemove', { key }),
        onDecide: (id, run) => ask(id, 'automationApprovalDecide', { id, run }),
        onApprovals: openApprovals,
        onResume: () => ask('pause', 'botsPause', { on: false }),
        onWake: () => ask('wake', 'botBoardWake', { on: true }),
        onAdd: (under, kind) => menu.under(under, [
          { label: t('botBoard.add.which'), disabled: true },
          ...botItems((bot) => ask('add', 'botBoardAdd', { paneId: bot.pane, kind })),
          { separator: true },
          { label: t('bot.sidebar.add'), icon: <Icon name="plus" size={12} />, action: openBotWizard },
        ]),
        onBot: openBotHome,
      }} />
  );
}
