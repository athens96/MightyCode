// A bot: the desktop's bot home (native/windows/web/src/shell) with the bot's reports under it; the list is the sidebar's. What only the
// computer may do (making, editing, copying, deleting a bot, its memory) is not offered.
import { useMemo, useState } from 'react'
import type { PushMessage } from '../../native/windows/web/src/bridge/protocol'
import { BotHomeView, type BotHomeActions } from '../../native/windows/web/src/shell/BotHome'
import { ReportCard } from '../../native/windows/web/src/shell/ReportBox'
import type { Store } from '../../native/windows/web/src/store/store'
import { useBotCalls, useBotClock } from './botCalls'
import { useBots, type Bot, type Bots as BotData } from './botData'
import { Conversation } from './Conversation'
import { botHome, botReports, loopRecord, otherClock, shellOf, snapshotOf } from './deskMap'
import { openAddress, visible } from './deskPage'
import { DeskDetail, useDeskStore } from './DeskScreen'
import { w } from './i18n'
import { useLoops } from './loopData'
import { Back, barred, Detail, Empty, Loading, type Screen } from './ui'

const nothing = () => {}
const none: ReadonlySet<string> = new Set()

export function Bots({ screen }: { screen: Screen }) {
  const read = useBots(screen)
  // A loop's own bot says what its loop does, as in the app.
  const loops = useLoops(screen).data?.loops
  const { view, route, go } = screen
  const { data } = read
  const { id, chat } = route.section === 'bots' ? route : {}
  useBotClock(data?.timeZone)
  const messages = useMemo(
    (): PushMessage[] => [
      { kind: 'snapshot', snapshot: snapshotOf(view.data) },
      { kind: 'shell', shell: shellOf(view.data, data, none, { connected: view.kind === 'online', respond: view.info.access.respond }) },
      { kind: 'loops', enabled: true, loops: (loops ?? []).map(loopRecord) },
    ],
    [data, loops, view.data, view.kind, view.info.access.respond],
  )
  const store = useDeskStore(messages)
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
    <Detail of={id && (chat ? id + '/chat' : id)} label={selected ? '@' + visible(selected.handle) : undefined}>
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
    </Detail>
  )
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
            {!view.info.access.execute && <small>{barred(view)}</small>}
            {home.approvals.length > 0 && view.kind === 'online' && !view.info.access.respond && <small>{w('hostOnly')}</small>}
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
