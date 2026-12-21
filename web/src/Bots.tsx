import { useState } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import { original, result, useBots, type Bot, type BotApproval, type Bots as BotData, type Report } from './botData'
import { Conversation } from './Conversation'
import { date, language, t, w, type Word } from './i18n'
import { Failure, label, pathId } from './protocol'
import { Back, Empty, Listing, Loading, Text, literal, useConfirm, useDetailFocus, useRead, useTask, type Screen } from './ui'

const states = { needsYou: 'waiting', working: 'running', asleep: 'asleep', idle: 'idle' } as const
const outcomes = { failed: 'error', report: 'report', needs: 'needs', ok: 'reportOk' } as const
// MC-515: a run's state and an original run's status in words; a state this page does not know shows none.
const runStates: Partial<Record<string, Word>> = {
  running: 'running',
  blocked: 'waiting',
  done: 'completed',
  skipped: 'runSkipped',
  failed: 'error',
  stopped: 'stopped',
}
const runStatuses: Partial<Record<string, Word>> = {
  running: 'running',
  completed: 'completed',
  error: 'error',
  stopped: 'stopped',
  queued: 'queued',
  idle: 'idle',
}
const word = (words: Partial<Record<string, Word>>, token: string) => {
  const key = Object.hasOwn(words, token) ? words[token] : undefined
  return key ? w(key) : undefined
}

/** MC-515: a time on the computer's clock, as the label beside it says, not the browser's. */
export function computerTime(time: string | null | undefined, timeZone: string) {
  if (!time) return '—'
  const value = new Date(time)
  if (!Number.isFinite(value.getTime())) return '—'
  try {
    return new Intl.DateTimeFormat(language, { dateStyle: 'short', timeStyle: 'short', timeZone }).format(value)
  } catch {
    return date(time)
  }
}

export function Bots({ screen }: { screen: Screen }) {
  const read = useBots(screen)
  const { view, route, go } = screen
  const { id, chat } = route.section === 'bots' ? route : {}
  const focus = useDetailFocus(read.data && id ? id + (chat ? '/chat' : '') : undefined)
  if (!read.supported) return <Empty icon="bot" title={w('unsupported')} />
  if (!read.data) return <Loading {...read} />
  const { bots, paused } = read.data
  const selected = bots.find((b) => b.id === id)
  const session = view.data.sessions.find((s) => s.id === id)
  const back = () => go({ section: 'bots' })
  if (!bots.length)
    return (
      <Empty icon="bot" title={w('emptyBots')}>
        <p>{w('scope')}</p>
      </Empty>
    )
  return (
    <div ref={focus.split} className={'split' + (id ? ' active' : '')}>
      <Listing>
        <h2>{t('phone.tabs.bots')}</h2>
        {paused && <small>{w('pausedBots')}</small>}
        {(['workspace', 'independent'] as const).map((kind) => {
          const rows = bots.filter((b) => b.kind === kind)
          if (!rows.length) return null
          return (
            <section className="group" key={kind}>
              <h3 className="groupTitle">{w(kind)}</h3>
              {rows.map((bot) => (
                <button
                  key={bot.id}
                  className="item plain window"
                  aria-current={id === bot.id ? 'true' : undefined}
                  onClick={() => go({ section: 'bots', id: bot.id })}
                >
                  <span className="itemLabel">
                    <strong>@{bot.handle}</strong>
                    <small>{bot.workspace ?? bot.title}</small>
                    <span className={'badge ' + states[bot.state]}>{w(states[bot.state])}</span>
                  </span>
                </button>
              ))}
            </section>
          )
        })}
      </Listing>
      <div className="detail" {...focus.detail} aria-label={selected ? '@' + selected.handle : undefined}>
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
          <BotPanel key={id} screen={screen} bot={selected} data={read.data} updating={read.updating} back={back} />
        )}
      </div>
    </div>
  )
}

type Command = 'sleep' | 'wake' | 'run' | 'enable' | 'disable'
const verbs = { sleep: 'sleep', wake: 'wake', run: 'runNow', enable: 'enableJob', disable: 'disableJob' } as const

function BotPanel({
  screen,
  bot,
  data,
  updating,
  back,
}: {
  screen: Screen
  bot: Bot
  data: BotData
  updating: boolean
  back: () => void
}) {
  const { desk, view, go } = screen
  const task = useTask()
  const [key, choose] = useState(bot.schedules[0]?.key)
  const confirm = useConfirm<Command>(!task.busy)
  const action = confirm.pending
  const job = bot.schedules.find((s) => s.key === key)
  const reports = data.reports.filter((r) => r.pane === bot.id)
  const requests = data.approvals.filter((r) => r.paneId === bot.id)
  const canWork = view.info.access.execute && !task.busy && !updating
  const canRun = canWork && job?.runnable && !bot.asleep && !data.paused
  const scheduleAction = action === 'run' || action === 'enable' || action === 'disable'
  function submit(op: Command) {
    if (!canWork || (op === 'run' && !canRun) || (scheduleAction && !job)) return
    const input = op === 'run' ? { job: job?.name } : scheduleAction ? { job: job?.key } : {}
    confirm.close()
    void task.run(async () => {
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
  return (
    <div className="editor">
      <div className="row">
        <Back onClick={back} />
        <div className="grow">
          <small>{bot.workspace ?? w('independent')}</small>
          <h2>@{bot.handle}</h2>
        </div>
        <span className={'badge ' + states[bot.state]}>{w(states[bot.state])}</span>
      </div>
      {bot.detail && <Text>{bot.detail}</Text>}
      {data.paused && <small>{w('pausedBots')}</small>}
      <div className="actions">
        <button
          className="primary"
          disabled={!view.data.sessions.some((s) => s.id === bot.id)}
          onClick={() => go({ section: 'bots', id: bot.id, chat: true })}
        >
          <Icon name="message-square" />
          {w('chat')}
        </button>
        <button
          disabled={!canWork || !!action}
          onClick={(e) => confirm.open(bot.asleep ? 'wake' : 'sleep', e.currentTarget)}
        >
          <Icon name={bot.asleep ? 'sun' : 'moon'} />
          {w(bot.asleep ? 'wake' : 'sleep')}
        </button>
      </div>
      <section className="stack panel pad">
        <div className="row spread">
          <h3>{w('schedules')}</h3>
          <small>
            {w('computerTime')} · {data.timeZone}
          </small>
        </div>
        {bot.schedules.length ? (
          <label>
            {w('schedules')}
            <select
              value={job?.key ?? ''}
              disabled={!!action || task.busy}
              onChange={(e) => {
                choose(e.target.value)
                task.clear()
              }}
            >
              {!job && (
                <option value="" disabled>
                  {w('schedules')}
                </option>
              )}
              {bot.schedules.map((j) => (
                <option value={j.key} key={j.key}>
                  {j.name} · {w(j.enabled ? 'enabled' : 'off')}
                </option>
              ))}
            </select>
          </label>
        ) : (
          <small>{w('noSchedules')}</small>
        )}
        {job && (
          <div>
            <small>{w('next')}</small>
            <strong>{computerTime(job.next, data.timeZone)}</strong>
          </div>
        )}
        <div className="actions">
          <button onClick={(e) => confirm.open('run', e.currentTarget)} disabled={!canRun || !!action}>
            <Icon name="play" />
            {w('runNow')}
          </button>
          {job?.own && (
            <button
              onClick={(e) => confirm.open(job.enabled ? 'disable' : 'enable', e.currentTarget)}
              disabled={!canWork || !!action}
            >
              {w(job.enabled ? 'disableJob' : 'enableJob')}
            </button>
          )}
        </div>
        {job && !job.runnable && job.enabled && !bot.asleep && !data.paused && <small>{w('reviewInApp')}</small>}
        {!view.info.access.execute && <small>{w('lockedHelp')}</small>}
      </section>
      {action && (
        <section className="panel stack pad" role="group" aria-label={w(verbs[action])} onKeyDown={confirm.onKeyDown}>
          <small>
            {label(view.host)} · @{bot.handle}
          </small>
          <h3>
            {w(verbs[action])}
            {scheduleAction && job ? ' · ' + job.name : ''}
          </h3>
          {action !== 'wake' && (
            <p>{w(action === 'sleep' ? 'sleepHelp' : action === 'run' ? 'runHelp' : 'scheduleHelp')}</p>
          )}
          <div className="actions">
            <button
              className="primary"
              onClick={() => submit(action)}
              disabled={!canWork || (scheduleAction && !job) || (action === 'run' && !canRun)}
            >
              {w('confirm')}
            </button>
            <button autoFocus onClick={confirm.close}>
              {w('cancel')}
            </button>
          </div>
        </section>
      )}
      {task.notice}
      {requests.map((request) => (
        <BotDecision screen={screen} pending={request} key={request.id} disabled={updating} paused={data.paused} />
      ))}
      <h3>
        {w('reports')} · {reports.length}
      </h3>
      {reports.map((report) => (
        <ReportCard screen={screen} report={report} key={report.id} />
      ))}
      {!reports.length && <small>{w('noResults')}</small>}
    </div>
  )
}

export function ReportCard({ report, screen }: { report: Report; screen: Screen }) {
  const [open, toggle] = useState(false)
  const { run, runId } = report
  const path = runId && open ? '/m1/sessions/' + pathId(report.pane) + '/runs/' + pathId(runId) : undefined
  const read = useRead(screen, path, screen.view.data.botsRevision, original)
  return (
    <article className="stack panel pad">
      <div className="row spread">
        <strong>
          @{report.handle} · {report.job ?? w('report')}
        </strong>
        <span className={report.status === 'failed' ? 'danger' : 'muted'}>{w(outcomes[report.status])}</span>
      </div>
      <small>
        {date(report.at)}
        {report.reason ? ' · ' + report.reason : ''}
      </small>
      <Text>{report.summary}</Text>
      {report.items.map((item, i) => (
        <div key={i}>
          <Text>{item.text}</Text>
          {item.url && (
            <small>
              <bdi>{literal(item.url)}</bdi>
            </small>
          )}
        </div>
      ))}
      {run && (
        <small>
          {[w('original'), run.name, date(run.at), word(runStates, run.state), run.id].filter(Boolean).join(' · ')}
        </small>
      )}
      <div className="actions">
        {runId && (
          <button aria-expanded={open} onClick={() => toggle(!open)}>
            {w('original')}
          </button>
        )}
        <button onClick={() => screen.go({ section: 'bots', id: report.pane, chat: true })}>{w('chat')}</button>
      </div>
      {open &&
        runId &&
        (read.data && read.data.id === runId && read.data.sessionId === report.pane ? (
          <section className="stack inset">
            <small>
              {[word(runStatuses, read.data.status), runId].filter(Boolean).join(' · ')}
            </small>
            <Text>{read.data.input}</Text>
            <Text>{read.data.result ?? w('noResults')}</Text>
          </section>
        ) : (
          <Loading {...read} />
        ))}
    </article>
  )
}

export function BotDecision({
  screen,
  pending,
  disabled,
  paused,
}: {
  screen: Screen
  pending: BotApproval
  disabled: boolean
  paused: boolean
}) {
  const { desk, view } = screen
  const task = useTask()
  const [sent, mark] = useState(false)
  function answer(action: 'approve' | 'skip') {
    if (sent || disabled || !view.info.access.respond || (paused && action === 'approve')) return
    void task.run(async (): Promise<Word> => {
      try {
        result.parse(
          await desk.command(view, '/m1/bot-approvals/' + pathId(pending.id) + '/' + action, {}, 'respond', {
            paneId: pending.paneId,
          }),
        )
        mark(true)
        return 'applied'
      } catch (error) {
        if (error instanceof Failure && ['gone', 'unknown', 'denied'].includes(error.reason)) mark(true)
        throw error
      }
    })
  }
  return (
    <article className="panel stack pad">
      <small>
        {label(view.host)} · @{pending.handle} · {date(pending.at)}
      </small>
      <h3>
        {pending.rule}
        {pending.workspace ? ' · ' + pending.workspace : ''}
      </h3>
      <div>
        <small>{w('topic')}</small>
        <Text>{pending.title || pending.subject}</Text>
        {pending.url && (
          <small>
            <bdi>{literal(pending.url)}</bdi>
          </small>
        )}
      </div>
      <div>
        <small>{w('impact')}</small>
        <Text>{pending.what}</Text>
      </div>
      {pending.preview && <Text>{pending.preview}</Text>}
      {view.info.access.respond ? (
        <div className="actions">
          <button
            className="primary"
            disabled={task.busy || sent || disabled || paused}
            onClick={() => answer('approve')}
          >
            {w('approveRun')}
          </button>
          <button disabled={task.busy || sent || disabled} onClick={() => answer('skip')}>
            {w('skipJob')}
          </button>
        </div>
      ) : (
        <small>{w('hostOnly')}</small>
      )}
      {task.notice}
    </article>
  )
}
