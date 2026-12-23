// A computer's reply in the shapes the desktop's own loop and bot screens read (MC-522). What an app does not send stays out of the
// record, so its screen leaves that part out; nothing is guessed. Every text passes `visible` first.
import type { LoopRecord } from '../../native/windows/web/src/loops/types'
import type { LoopRound, LoopRoundsAnswer } from '../../native/windows/web/src/loops/rounds'
import type { BotHomeModel } from '../../native/windows/web/src/shell/botHomeRules'
import type { BotReport } from '../../native/windows/web/src/shell/reportRules'
import type { PaneInfo, SidebarBot, Tone } from '../../native/windows/web/src/shell/types'
import type { AppSnapshot } from '../../native/windows/web/src/store/models'
import type { Bot, Bots, Report } from './botData'
import { visible } from './deskPage'
import type { Loop, Rounds } from './loopData'
import type { Session, State } from './protocol'

/** The panes and workspaces this browser sees, as much of the desktop's snapshot as the screens read. */
export function snapshotOf(data: State): AppSnapshot {
  return {
    version: 1,
    workspaces: data.workspaces.map((item) => ({ id: item.id, name: visible(item.name), path: '', createdAt: '' })),
    sessions: data.sessions.map((item) => ({ id: item.id, workspaceId: item.workspaceId, title: visible(item.title), provider: item.provider, status: item.status })),
    activeWorkspaceId: data.workspaces[0]?.id,
  } as unknown as AppSnapshot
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
