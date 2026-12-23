// The bots: the desktop's 봇 tab and bot home (native/windows/web/src/shell) over the bots this browser sees, with the bot's
// reports under them. What only the computer may do (making, editing, copying, deleting a bot, its memory) is not offered.
import { useEffect, useMemo, useState } from 'react'
import type { Offers } from '../../native/windows/web/src/app/offers'
import type { PushMessage } from '../../native/windows/web/src/bridge/protocol'
import { BotHomeView, openBotHomeEvent, type BotHomeActions } from '../../native/windows/web/src/shell/BotHome'
import { BotTab } from '../../native/windows/web/src/shell/BotList'
import { setBotClock } from '../../native/windows/web/src/shell/botTime'
import { ReportCard } from '../../native/windows/web/src/shell/ReportBox'
import type { ShellModel } from '../../native/windows/web/src/shell/types'
import type { Store } from '../../native/windows/web/src/store/store'
import { original, result, useBots, type Bot, type Bots as BotData } from './botData'
import { Conversation } from './Conversation'
import { botHome, botReports, botRows, loopRecord, onClock, otherClock, snapshotOf } from './deskMap'
import { openAddress, visible, type Args } from './deskPage'
import { DeskDetail, DeskList, useAsk, useDeskServices, useDeskStore, useSend } from './DeskScreen'
import { t, w } from './i18n'
import { useLoops } from './loopData'
import { Failure, label, pathId } from './protocol'
import { Back, Empty, Loading, useDetailFocus, type Screen } from './ui'

const none: never[] = []
const nothing = () => {}

export function Bots({ screen }: { screen: Screen }) {
  const read = useBots(screen)
  // The bots loops made for themselves stand in a group of their own, as in the app.
  const loops = useLoops(screen).data?.loops
  const { view, route, go } = screen
  const { data } = read
  const { id, chat } = route.section === 'bots' ? route : {}
  const zone = data?.timeZone
  useMemo(() => {
    if (zone) setBotClock(() => new Date(onClock(new Date().toISOString(), zone)))
  }, [zone])
  const rows = useMemo(() => (data ? botRows(data, view.data.sessions) : { bots: none, panes: none }), [data, view.data.sessions])
  const messages = useMemo((): PushMessage[] => {
    const shell = { ...rows, workspaces: [], automationPaused: data?.paused ?? false }
    return [
      { kind: 'snapshot', snapshot: snapshotOf(view.data) },
      { kind: 'shell', shell: shell as unknown as ShellModel },
      { kind: 'loops', enabled: true, loops: (loops ?? []).map(loopRecord) },
    ]
  }, [data, rows, loops, view.data])
  const store = useDeskStore(messages)
  const focus = useDetailFocus(data && id ? id + (chat ? '/chat' : '') : undefined)
  useEffect(() => {
    const open = (event: Event) => go({ section: 'bots', id: (event as CustomEvent<string>).detail })
    window.addEventListener(openBotHomeEvent, open)
    return () => window.removeEventListener(openBotHomeEvent, open)
  }, [go])
  const list = useBotCalls({ screen, store, data, updating: read.updating })
  if (!read.supported) return <Empty icon="bot" title={w('unsupported')} />
  if (!data) return <Loading {...read} />
  const selected = data.bots.find((b) => b.id === id)
  const session = view.data.sessions.find((s) => s.id === id)
  const back = () => go({ section: 'bots' })
  if (!data.bots.length)
    return (
      <Empty icon="bot" title={w('emptyBots')}>
        <p>{w('scope')}</p>
      </Empty>
    )
  return (
    <div ref={focus.split} className={'split' + (id ? ' active' : '')}>
      <DeskList services={list.services} offers={list.offers} title={t('phone.tabs.bots')} notes={list.notice}>
        {(search) => <BotTab bots={rows.bots} activeId={id} search={search} workspaces={none} focus={undefined} onFocused={nothing} />}
      </DeskList>
      <div className="detail" {...focus.detail} aria-label={selected ? '@' + visible(selected.handle) : undefined}>
        {!selected ? (
          <Empty icon="bot" title={w(id ? 'gone' : 'selectBot')}>
            {id && <Back onClick={back} />}
          </Empty>
        ) : chat && session ? (
          <Conversation
            key={id}
            screen={screen}
            session={session}
            source={'@' + selected.handle}
            back={() => go({ section: 'bots', id })}
          />
        ) : (
          <Home key={id} screen={screen} store={store} bot={selected} data={data} updating={read.updating} back={back} />
        )}
      </div>
      {list.dialog}
    </div>
  )
}

type Command = 'sleep' | 'wake' | 'run' | 'enable' | 'disable'
const verbs = { sleep: 'sleep', wake: 'wake', run: 'runNow', enable: 'enableJob', disable: 'disableJob' } as const
const helps = { sleep: 'sleepHelp', wake: undefined, run: 'runHelp', enable: 'scheduleHelp', disable: 'scheduleHelp' } as const
// The desktop's call each stands for, whose controls are drawn disabled when it may not be made.
const methods = { sleep: 'botSleep', wake: 'botSleep', run: 'botHomeRun', enable: 'botHomeJob', disable: 'botHomeJob' } as const
const offered: readonly string[] = [...Object.values(methods), 'botHome', 'selectSession', 'automationApprovalDecide']

type Calls = { screen: Screen; store: Store; data: BotData | undefined; updating: boolean }
/** The desktop's calls about a bot, answered with this browser's commands, each asked first as before. */
function useBotCalls({ screen, store, data, updating }: Calls) {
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
  return { services, offers, dialog, notice: task.notice, command, settle }
}

type HomeProps = { screen: Screen; store: Store; bot: Bot; data: BotData; updating: boolean; back: () => void }
function Home({ screen, store, bot, data, updating, back }: HomeProps) {
  const { view, go } = screen
  const [open, toggle] = useState<string>()
  const { services, offers, dialog, notice, command, settle } = useBotCalls({ screen, store, data, updating })
  const home = useMemo(() => botHome(data, bot.id, w('reviewInApp')), [data, bot.id])
  const reports = useMemo(() => botReports(data, bot.id), [data, bot.id])
  if (!home) return null
  const chat = () => go({ section: 'bots', id: bot.id, chat: true })
  const job = (key: string) => bot.schedules.find((item) => item.key === key)
  // A failure is told in the bar; here it only ends the call.
  const over = (done: Promise<void>) => void done.catch(nothing)
  const actions: BotHomeActions = {
    onRun: (key) => over(command(bot, 'run', job(key))),
    onTurn: (key, on) => over(command(bot, on ? 'enable' : 'disable', job(key))),
    onDecide: (id, run) => over(settle(id, run)),
    onSleep: (on) => over(command(bot, on ? 'sleep' : 'wake')),
    onOpenPane: chat,
    onOpenUrl: openAddress,
  }
  return (
    <>
      <DeskDetail
        back={back}
        services={services}
        offers={offers}
        bar={
          <>
            <button className="primary" disabled={offers.off('selectSession', bot.id)} onClick={chat}>
              {w('chat')}
            </button>
            {otherClock(data.timeZone) && (
              <small>
                {w('computerTime')} · {data.timeZone}
              </small>
            )}
            {!view.info.access.execute && <small>{w('lockedHelp')}</small>}
            {home.approvals.length > 0 && !view.info.access.respond && <small>{w('hostOnly')}</small>}
            {notice}
          </>
        }
      >
        <section className="bot-home">
          <BotHomeView
            home={home}
            note={bot.detail ? visible(bot.detail) : null}
            busy={null}
            actions={actions}
            reports={
              <section data-testid="bot-home-reports">
                <h3 className="report-day">
                  {w('reports')} · {reports.length}
                </h3>
                {reports.map((report) => (
                  <ReportCard
                    key={report.id}
                    report={report}
                    expanded={open === report.id}
                    onToggle={() => toggle(open === report.id ? undefined : report.id)}
                    onOpenPane={chat}
                    onGo={chat}
                    onRerun={nothing}
                    onThumb={nothing}
                    onOpenUrl={openAddress}
                  />
                ))}
                {!reports.length && <p className="bot-home-empty">{w('noResults')}</p>}
              </section>
            }
          />
        </section>
      </DeskDetail>
      {dialog}
    </>
  )
}
