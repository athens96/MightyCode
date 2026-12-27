// A computer's reply in the shapes the desktop's own loop and bot screens read (MC-522). What an app does not send stays out of the
// record, so its screen leaves that part out; nothing is guessed. Every text passes `visible` first.
import { summarizeWork, workText } from '../../mobile/src/api/my-work'
import type { MenuRow, Pills } from '../../native/windows/web/src/composer/menus'
import type { ComposerState } from '../../native/windows/web/src/composer/types'
import type { LoopRecord } from '../../native/windows/web/src/loops/types'
import type { LoopRound, LoopRoundsAnswer } from '../../native/windows/web/src/loops/rounds'
import type { BotHomeModel } from '../../native/windows/web/src/shell/botHomeRules'
import type { BotReport } from '../../native/windows/web/src/shell/reportRules'
import type { Counts, PaneInfo, ShellModel, SidebarBot, SidebarItem, SidebarWorkspace, Tone } from '../../native/windows/web/src/shell/types'
import type { AppSnapshot, RunSession } from '../../native/windows/web/src/store/models'
import { stillBots, stillState } from './away'
import type { Bot, Bots, Report } from './botData'
import { visible } from './deskPage'
import { date, t, w } from './i18n'
import type { Loop, Rounds } from './loopData'
import type { Session, State } from './protocol'
import type { Detail, PaneSettings } from './sessions'
import { needsYou } from './ui'

/** What the page around the desktop's screens knows: the pane and workspace shown, and the colours drawn. */
export interface Shown {
  paneId?: string
  workspaceId?: string
  theme?: 'light' | 'dark'
  bots?: boolean
}
/** The panes and workspaces this browser sees, as much of the desktop's snapshot as the screens read. */
export function snapshotOf(data: State, shown: Shown = { workspaceId: data.workspaces[0]?.id }): AppSnapshot {
  return {
    version: 1,
    workspaces: data.workspaces.map((item) => ({ id: item.id, name: visible(item.name), path: '', createdAt: '' })),
    sessions: data.sessions.map((item) => ({ id: item.id, workspaceId: item.workspaceId, title: visible(item.title), provider: item.provider, status: item.status })),
    activeWorkspaceId: shown.workspaceId,
    activeSessionId: shown.paneId,
    theme: shown.theme,
    botsEnabled: shown.bots,
  } as unknown as AppSnapshot
}

const settledTone = { completed: 'done', error: 'err', stopped: 'stop', idle: 'idle', running: 'run' } as const
const toneOf = (session: Session): Tone => (needsYou(session) ? 'wait' : settledTone[session.status])

/** One pane as the desktop's sidebar row reads it. An app from before MC-524 sends no row: its state, agent and last change are said. */
export function paneInfo(item: Session, sessions: readonly Session[], respond = true): PaneInfo {
  const session = visible(item)
  const { row } = session
  // The computer's row label includes all cards, including ones this browser cannot answer.
  const work = needsYou(item) ? summarizeWork([item], { respond }) : undefined
  const wait = work?.computer
    ? (work.requests ? workText(t).requests(work.requests) : workText(t).computer(work.computer))
    : row?.wait ?? (!row && work ? w('waiting') : undefined)
  const source = row?.forkedFrom && sessions.find((other) => other.id === row.forkedFrom)
  return {
    id: item.id,
    workspaceId: item.workspaceId,
    title: session.title || session.provider,
    help: '',
    kind: 'claude',
    provider: session.provider,
    beta: row?.beta ?? false,
    tone: row?.tone ?? toneOf(item),
    word: '',
    settled: row?.settled ?? !['wait', 'run', 'err'].includes(toneOf(item)),
    agent: row?.agent ?? session.provider,
    agentLabel: row?.agentLabel ?? session.provider,
    meta: row?.meta ?? '· ' + date(session.updatedAt),
    wait,
    tabMark: false,
    waiting: 0,
    dashMeta: '',
    activityError: false,
    worktree: row?.worktree,
    bot: row?.bot,
    ...(source ? { forkedFrom: { paneId: source.id, title: visible(source.title) } } : {}),
  }
}

/** A workspace's marks, counted as the desktop counts them (shell.rs `badges`). */
export function countsOf(sessions: readonly Session[], respond = true): Counts {
  const { questions, permissions } = summarizeWork(sessions, { respond })
  const counts: Counts = { questions, permissions, errors: 0, running: 0, done: 0, stopped: 0, idle: 0 }
  const names = { err: 'errors', run: 'running', done: 'done', stop: 'stopped', idle: 'idle' } as const
  for (const session of sessions) {
    const tone = session.row?.tone ?? toneOf(session)
    if (tone !== 'wait') counts[names[tone]]++
  }
  return counts
}

/** The panes under each workspace in the app's order: a delegated child stands under its parent, whichever workspace it works in. */
export function sidebarWorkspaces(data: State, closed: ReadonlySet<string>, respond = true): SidebarWorkspace[] {
  const ids = new Set(data.sessions.map((item) => item.id))
  const top = new Map<string, Session[]>(data.workspaces.map((item) => [item.id, []]))
  const under = new Map<string, Session[]>()
  const own = new Map<string, Session[]>(data.workspaces.map((item) => [item.id, []]))
  for (const session of data.sessions) {
    own.get(session.workspaceId)?.push(session)
    const parent = session.row?.child?.parent
    if (parent && parent !== session.id && ids.has(parent)) under.set(parent, [...(under.get(parent) ?? []), session])
    else top.get(session.workspaceId)?.push(session)
  }
  const place = (session: Session, depth: number, seen: ReadonlySet<string>): SidebarItem[] => {
    if (seen.has(session.id)) return []
    const child = visible(session.row?.child)
    const next = new Set(seen).add(session.id)
    return [
      { type: 'pane', id: session.id, depth, ...(depth && child && !needsYou(session) ? { stateWord: child.word, stateTone: child.tone } : {}) },
      ...(under.get(session.id) ?? []).flatMap((item) => place(item, 1, next)),
    ]
  }
  return data.workspaces.map((item) => {
    const expanded = !closed.has(item.id)
    return {
      id: item.id,
      name: visible(item.name),
      path: '',
      local: true,
      counts: countsOf(own.get(item.id) ?? [], respond),
      expanded,
      items: expanded ? (top.get(item.id) ?? []).flatMap((session) => place(session, 0, new Set())) : undefined,
    }
  })
}

/** The desktop's frame, as much of it as its sidebar reads. */
export function shellOf(
  state: State,
  bots: Bots | undefined,
  closed: ReadonlySet<string>,
  { version = '', respond = true, connected = true }: { version?: string; respond?: boolean; connected?: boolean } = {},
): ShellModel {
  const data = connected ? state : stillState(state)
  const rows = bots ? botRows(connected ? bots : stillBots(bots), data.sessions) : { bots: [], panes: [] }
  const states = new Map(rows.panes.map((item) => [item.id, item]))
  const known = new Set(data.sessions.map((item) => item.id))
  const panes = data.sessions.map((item) => {
    const info = paneInfo(item, data.sessions, respond)
    const bot = states.get(item.id)
    return bot ? { ...info, tone: bot.tone, attention: bot.attention, activity: bot.activity } : info
  })
  return {
    version,
    panes: [...panes, ...rows.panes.filter((item) => !known.has(item.id))],
    entry: countsOf(data.sessions, respond),
    workspaces: sidebarWorkspaces(data, closed, respond),
    bots: rows.bots,
    automationPaused: bots?.paused ?? false,
  } as unknown as ShellModel
}

const ended = ['passed', 'failed', 'stopped']

export function loopRecord(loop: Loop): LoopRecord {
  const item = visible(loop)
  // The criteria and commands a stop was about stay on the computer: the reason alone, said in the page's words.
  const stop = item.stopDetail ?? (item.stopReason ? { reason: item.stopReason, phase: 'iteration' } : undefined)
  const { guard, ...rest } = item
  const record: Omit<LoopRecord, 'guard'> = {
    ...rest,
    startedAt: item.startedAt ?? '',
    criteria: item.criteria.map(({ evidence, ...c }) => ({
      ...c,
      check: { kind: '' },
      evidence: evidence && { ...evidence, level: evidence.level ?? c.level },
    })),
    iterations: item.iterations.map((row) => ({ ...row, kind: row.kind ?? (row.n === 1 ? 'build' : 'repair'), costUsd: row.costUsd ?? 0 })),
    stopDetail: stop && ended.includes(item.state) ? { ...stop, criteria: [] } : null,
  }
  // An app from before MC-522 tells no guard; the desktop's screens leave its card out then.
  return (guard ? { ...record, guard } : record) as LoopRecord
}

const roundOf = (round: Rounds['rounds'][string]): LoopRound => ({
  ...round,
  plan: round.plan.map((step) => ({ ...step, files: step.files ?? 0 })),
  uses: round.uses ?? {},
  helpers: round.helpers ?? [],
})
export function loopRounds(answer: Rounds): LoopRoundsAnswer {
  const shown = visible(answer)
  return {
    rounds: Object.fromEntries(Object.entries(shown.rounds).map(([id, round]) => [id, roundOf(round)])),
    live: shown.live ? roundOf(shown.live) : null,
  }
}

function offset(zone: string, at: number): number | undefined {
  const fixed = /^UTC(?:([+-])(\d\d):(\d\d))?$/.exec(zone)
  if (fixed) return (fixed[1] === '-' ? -1 : 1) * (Number(fixed[2] ?? 0) * 60 + Number(fixed[3] ?? 0))
  try {
    const name = new Intl.DateTimeFormat('en-US', { timeZone: zone, timeZoneName: 'longOffset' }).formatToParts(at).find((part) => part.type === 'timeZoneName')
    const parts = /^GMT(?:([+-])(\d\d):(\d\d))?$/.exec(name?.value ?? '')
    return parts ? (parts[1] === '-' ? -1 : 1) * (Number(parts[2] ?? 0) * 60 + Number(parts[3] ?? 0)) : undefined
  } catch {
    return undefined
  }
}
/**
 * MC-515: a moment as the computer's clock reads it, written without a zone, so the desktop's own words for a time (today 09:00) say
 * that clock and not the browser's. A zone this browser cannot read leaves the moment as it is.
 */
export function onClock(at: string, zone: string): string {
  const time = Date.parse(at)
  const minutes = Number.isNaN(time) ? undefined : offset(zone, time)
  return minutes === undefined ? at : new Date(time + minutes * 60_000).toISOString().slice(0, 19)
}
/** Whether the computer's clock reads another time than this browser's. */
export function otherClock(zone: string): boolean {
  const now = new Date()
  const minutes = offset(zone, now.getTime())
  return minutes === undefined || minutes !== -now.getTimezoneOffset()
}

const clocked = (at: string | null | undefined, zone: string) => (at ? onClock(at, zone) : undefined)

function tone(bot: Bot, session: Session | undefined): Tone {
  if (bot.state === 'needsYou') return 'wait'
  if (bot.state === 'working') return 'run'
  return ({ completed: 'done', error: 'err', stopped: 'stop' } as const)[session?.status as 'completed'] ?? 'idle'
}

/** The rows of the desktop's bot list, and the panes they stand for. */
export function botRows(answer: Bots, sessions: readonly Session[]): { bots: SidebarBot[]; panes: PaneInfo[] } {
  const data = visible(answer)
  const zone = data.timeZone
  const bots = data.bots.map((bot): SidebarBot => {
    const next = bot.schedules.find((job) => job.name === bot.nextJob)
    const last = newest(data.reports.filter((report) => report.pane === bot.id))[0]
    return {
      id: bot.id,
      handle: bot.handle,
      ...(bot.kind === 'workspace' ? { workspace: bot.workspace, workspaceId: bot.workspaceId ?? bot.id } : {}),
      asleep: bot.asleep,
      jobs: bot.schedules.length,
      nextRun: clocked(bot.nextRun, zone),
      nextJob: bot.nextJob,
      nextWhen: next?.what,
      ...(last ? { report: { id: last.id, status: last.status, summary: last.summary, at: onClock(last.at, zone), unread: last.unread ?? false } } : {}),
    }
  })
  const panes = data.bots.map((bot): PaneInfo => {
    const session = sessions.find((item) => item.id === bot.id)
    const waits = bot.state === 'needsYou'
    return {
      id: bot.id,
      workspaceId: bot.workspaceId ?? '',
      title: visible(session?.title ?? bot.title ?? ''),
      help: '',
      kind: 'claude',
      provider: session?.provider ?? '',
      agent: session?.provider,
      beta: false,
      tone: tone(bot, session),
      word: '',
      settled: true,
      meta: '',
      tabMark: false,
      waiting: 0,
      dashMeta: '',
      activityError: false,
      ...(waits && bot.detail ? { attention: { kind: 'question', text: bot.detail, help: bot.detail } } : {}),
      ...(bot.state === 'working' && bot.detail ? { activity: bot.detail } : {}),
      bot: bot.handle,
    }
  })
  return { bots, panes }
}

const newest = <T extends { at: string }>(rows: readonly T[]) => [...rows].sort((a, b) => (Date.parse(b.at) || 0) - (Date.parse(a.at) || 0))

/** One bot as the desktop's bot home reads it. `held` says why a schedule that is on still cannot run, when the app tells no reason. */
export function botHome(answer: Bots, id: string, held: string): BotHomeModel | undefined {
  const data = visible(answer)
  const zone = data.timeZone
  const bot = data.bots.find((item) => item.id === id)
  if (!bot) return undefined
  return {
    pane: bot.id,
    handle: bot.handle,
    title: bot.title ?? '',
    agent: bot.agent ?? '',
    workspace: bot.workspace,
    permission: bot.permission ?? '',
    wide: bot.wide ?? false,
    asleep: bot.asleep,
    muted: bot.muted ?? false,
    paused: data.paused,
    spent: bot.spent,
    budget: bot.budget,
    approvals: data.approvals
      .filter((item) => item.paneId === bot.id)
      .map((item) => ({ ...item, name: item.rule, title: item.title ?? '', at: onClock(item.at, zone) })),
    jobs: bot.schedules.map((job) => ({
      ...job,
      kind: '',
      schedule: true,
      what: job.what ?? '',
      next: clocked(job.next, zone),
      why: job.why ?? (job.enabled && !job.runnable && !bot.asleep && !data.paused ? held : undefined),
      last: job.last && { ...job.last, at: onClock(job.last.at, zone) },
    })),
    runs: bot.runs?.map((run) => ({ ...run, at: onClock(run.at, zone) })),
    metrics: bot.metrics,
  }
}

/** A bot's reports as the desktop's cards read them, newest first. */
export function botReports(answer: Bots, id: string): BotReport[] {
  return newest(answer.reports.filter((report) => report.pane === id)).map((report) => reportCard(report, answer.timeZone))
}
function reportCard(report: Report, zone: string): BotReport {
  const { runId, repeat, read, run: _, ...rest } = visible(report)
  return { ...rest, at: onClock(report.at, zone), read: read ?? true, repeat: repeat ?? 1, run: runId }
}

/** What the page knows of the pane's words besides the computer's reply: the draft, and whether it may change or go. */
export interface Writing {
  text: string
  /** The draft may go: it is not too long, and no earlier send waits for its answer. */
  free: boolean
  stopping: boolean
}
/**
 * The desktop's input box state (mighty-composer composer.rs `composer_state`) from what a pane's reply says. The page has no
 * runtime, attachments or worktree to say anything of. `undefined` settings and values (an app from before MC-524) leave the pills out.
 */
export function composerState(data: Detail, { text, free, stopping }: Writing): ComposerState {
  const busy = data.session.status === 'running'
  const written = text.trim().length > 0
  const primary = !busy ? 'send' : written ? 'queue' : 'stop'
  return {
    paneId: data.session.id,
    kind: 'claude',
    busy,
    starting: false,
    stopping,
    canSend: !busy && written && free,
    checkingModels: false,
    attachmentsLoading: false,
    placeholderKey: busy ? 'composer.placeholder.busyQueue' : 'composer.placeholder.idle',
    blocked: null,
    install: false,
    hold: null,
    primary,
    primaryEnabled: primary === 'stop' ? !stopping : written && free,
    worktree: false,
    worktreeEnabled: false,
    queue: {
      held: [],
      items: data.queued.map((item) => ({ id: item.id, text: visible(item.text), attachments: [], runNow: null })),
      waitsOnBackground: null,
      // The rows are the computer's: they are read here, not changed.
      remote: { actions: false },
    },
    attachments: [],
    attachmentError: null,
    attachmentsAllowed: false,
    pills: composerPills(data),
    header: { word: '', tone: '', timed: false, rest: '', help: '' },
    worktreeAgents: [],
  }
}

/** The toolbar's values: the app's own words for them, or on an older app the names of the choices it lets this browser make. */
function composerPills({ composer, settings, session }: Detail): Pills | null {
  if (!composer && !settings) return null
  const named = (list: { id: string; label: string }[], id: string) => list.find((option) => option.id === id)?.label ?? id
  const shown = visible(composer) ?? {
    model: visible(named(settings!.options.models, settings!.model)),
    permission: visible(named(settings!.options.permissionModes, settings!.permissionMode)),
    unlocked: settings!.permissionMode === 'fullAccess',
    showsEffort: false,
    effort: '',
    showsFast: false,
    fast: false,
  }
  const locked = lockedSettings(settings, session)
  return {
    ...shown,
    provider: session.provider,
    modelTip: [shown.model, locked].filter(Boolean).join('\n'),
    permissionHelp: [shown.permission, locked].filter(Boolean).join('\n'),
    // Effort and Fast are read here, never changed.
    effortEnabled: false,
    effortTip: shown.effort,
    fastEnabled: false,
    moreOn: false,
    contextPercent: shown.contextPercent ?? null,
    resuming: false,
  }
}

/** Why the pane's model and permission mode cannot change now, for a browser the computer lets change them. */
export function lockedSettings(settings: Detail['settings'], session: Session): string | undefined {
  if (!settings) return undefined
  // A pane in full access stays the desktop's to change, whatever an older host says about `editable`.
  if (settings.permissionMode === 'fullAccess') return w('fullAccessDesktop')
  return session.status === 'running' || !settings.editable ? w('settingsWhileRunning') : undefined
}

export type SettingChange = { model: string } | { permissionMode: string }
type Asked = { row: MenuRow; ask?: SettingChange }
/**
 * A pill's menu, and what each of its rows asks for. The narrow toolbar has one menu (`options`): the thinking effort, read only,
 * and the permission modes. Rows are off where this browser may not change them, or not now.
 */
export function settingRows(data: Detail, menu: string, mayChange: boolean, effort: string): { rows: MenuRow[]; asks: (SettingChange | undefined)[] } {
  const { settings, composer, session } = data
  const locked = lockedSettings(settings, session)
  const model = menu === 'model'
  const shown = visible(composer)
  const current = model ? settings?.model : settings?.permissionMode
  const list = (model ? settings?.options.models : settings?.options.permissionModes) ?? []
  const asked: Asked[] = []
  const read = (text: string) => asked.push({ row: { kind: 'choice', text, enabled: false, checked: true } })
  if (menu === 'options' && shown?.showsEffort) {
    asked.push({ row: { kind: 'header', text: effort } })
    read(shown.effort)
  }
  asked.push({ row: { kind: 'header', text: w(model ? 'model' : 'permission') } })
  // A mode this browser cannot choose is still the one in effect.
  if (!list.some((option) => option.id === current)) read((model ? shown?.model : shown?.permission) ?? visible(current ?? ''))
  for (const { id, label } of list) {
    const checked = id === current
    const ask = checked ? undefined : model ? { model: id } : { permissionMode: id }
    asked.push({ row: { kind: 'choice', text: visible(label), enabled: mayChange && !locked, checked }, ask })
  }
  if (locked) asked.push({ row: { kind: 'note', text: locked } })
  return { rows: asked.map((item) => item.row), asks: asked.map((item) => item.ask) }
}

/** The pane as the desktop's input box reads it: its first words, and the requests ↑ and ↓ walk through. */
export function composerSession(data: Detail, draft: string): RunSession {
  const { id, workspaceId, provider, status, title } = data.session
  const asked = data.entries.filter((entry) => entry.kind === 'user').map((entry) => ({ id: entry.id, input: entry.text }))
  return { id, workspaceId, provider, status, title: visible(title), kind: 'claude', draft, graphRuns: asked } as unknown as RunSession
}
