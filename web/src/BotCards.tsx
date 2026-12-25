// A bot's report and approval as the web's inbox shows them.
import { useState } from 'react'
import { original, result, type BotApproval, type Report } from './botData'
import { date, t, w, type Word } from './i18n'
import { Failure, label, pathId } from './protocol'
import { Loading, Text, literal, useRead, useTask, type Screen } from './ui'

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
  const off = disabled || !view.info.access.respond
  function answer(action: 'approve' | 'skip') {
    if (sent || off || (paused && action === 'approve')) return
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
      {view.info.access.respond || view.kind === 'stored' ? (
        <div className="actions">
          <button
            className="primary"
            disabled={task.busy || sent || off || paused}
            onClick={() => answer('approve')}
          >
            {w('approveRun')}
          </button>
          <button disabled={task.busy || sent || off} onClick={() => answer('skip')}>
            {w('skipJob')}
          </button>
        </div>
      ) : (
        <small>{w('hostOnly')}</small>
      )}
      {view.kind === 'stored' && <small>{t('web.client.awayInbox')}</small>}
      {task.notice}
    </article>
  )
}
