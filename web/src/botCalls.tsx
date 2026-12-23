// The desktop's calls about a bot, for the sidebar's row menu and the bot home alike.
import { useMemo, useState } from 'react'
import type { Offers } from '../../native/windows/web/src/app/offers'
import { setBotClock } from '../../native/windows/web/src/shell/botTime'
import type { Store } from '../../native/windows/web/src/store/store'
import { original, result, type Bot, type Bots as BotData } from './botData'
import { onClock } from './deskMap'
import { openAddress, visible, type Args } from './deskPage'
import { useAsk, useDeskServices, useSend } from './DeskScreen'
import { w } from './i18n'
import { Failure, label, pathId } from './protocol'
import type { Screen } from './ui'

/** The bots' times are said by the computer's clock (MC-515). */
export function useBotClock(zone: string | undefined) {
  useMemo(() => {
    if (zone) setBotClock(() => new Date(onClock(new Date().toISOString(), zone)))
  }, [zone])
}

type Command = 'sleep' | 'wake' | 'run' | 'enable' | 'disable'
const verbs = { sleep: 'sleep', wake: 'wake', run: 'runNow', enable: 'enableJob', disable: 'disableJob' } as const
const helps = { sleep: 'sleepHelp', wake: undefined, run: 'runHelp', enable: 'scheduleHelp', disable: 'scheduleHelp' } as const
// The desktop's call each stands for, whose controls are drawn disabled when it may not be made.
const methods = { sleep: 'botSleep', wake: 'botSleep', run: 'botHomeRun', enable: 'botHomeJob', disable: 'botHomeJob' } as const
const offered: readonly string[] = [...Object.values(methods), 'botHome', 'selectSession', 'automationApprovalDecide']

export type BotCalls = { screen: Screen; store: Store; data: BotData | undefined; updating: boolean }
/** The desktop's calls about a bot, answered with this browser's commands, each asked first as before. */
export function useBotCalls({ screen, store, data, updating }: BotCalls) {
  const { desk, view, go } = screen
  const task = useSend(true)
  const [decided, decide] = useState<readonly string[]>([])
  const busy = task.busy || updating
  const offers: Offers = {
    has: (method) => offered.includes(method),
    off: (method, id) => {
      if (method === 'botHome') return false
      if (method === 'selectSession') return !view.data.sessions.some((s) => s.id === id)
      if (method === 'automationApprovalDecide') return busy || !view.info.access.respond || decided.includes(id ?? '')
      return busy || !view.info.access.execute
    },
  }
  const answer = (method: string, args: Args) => {
    if (method === 'openUrl') return openAddress(args.url)
    if (method === 'selectSession') return go({ section: 'bots', id: String(args.id) })
    if (method === 'botReportDetail') return whole(String(args.id))
    const bot = method === 'botSleep' && data?.bots.find((item) => item.id === args.paneId)
    return bot ? command(bot, args.asleep === true ? 'sleep' : 'wake') : null
  }
  const services = useDeskServices(store, answer)
  const { ask, dialog } = useAsk(services, offers, label(view.host), busy)

  /** A report's run in full, read from its own pane. */
  async function whole(id: string) {
    const report = data?.reports.find((item) => item.id === id)
    if (!report?.runId) return null
    const run = await desk.read(view, '/m1/sessions/' + pathId(report.pane) + '/runs/' + pathId(report.runId), original)
    if (run.id !== report.runId || run.sessionId !== report.pane) throw new Failure('protocol')
    return { body: visible(run.result ?? w('noResults')), files: [], steps: [] }
  }
  async function command(bot: Bot, op: Command, job?: Bot['schedules'][number]) {
    const method = methods[op]
    if (offers.off(method)) return
    const help = helps[op]
    const title = '@' + visible(bot.handle) + ' · ' + w(verbs[op]) + (job ? ' · ' + visible(job.name) : '')
    if (!(await ask({ title, body: help && w(help), method, id: bot.id }))) return
    await task.send(async () => {
      const input = op === 'run' ? { job: job?.name } : job ? { job: job.key } : {}
      const reply = result.parse(
        await desk.command(view, '/m1/bots/' + pathId(bot.handle) + '/' + op, input, 'execute', {
          paneId: bot.id,
          ...(op === 'run' && job ? { jobKey: job.key } : {}),
        }),
      )
      if (reply.outcome === 'failed') throw new Failure('failed')
      if (reply.outcome === 'skipped') return 'noFire'
      return op === 'run' ? 'received' : 'applied'
    })
  }
  async function settle(id: string, run: boolean) {
    const pending = data?.approvals.find((item) => item.id === id)
    if (!pending || offers.off('automationApprovalDecide', id) || (run && data?.paused)) return
    const path = '/m1/bot-approvals/' + pathId(id) + '/' + (run ? 'approve' : 'skip')
    await task.send(async () => {
      try {
        result.parse(await desk.command(view, path, {}, 'respond', { paneId: pending.paneId }))
        decide((before) => [...before, id])
        return 'applied'
      } catch (error) {
        if (error instanceof Failure && ['gone', 'unknown', 'denied'].includes(error.reason)) decide((before) => [...before, id])
        throw error
      }
    })
  }
  return { services, offers, answer, dialog, notice: task.notice, command, settle }
}
