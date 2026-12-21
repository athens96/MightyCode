import { useId, useState } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import { date, language, t, w, type Word } from './i18n'
import { draft, loop, loopReason, loopStatus, rounds, useLoops, type Draft, type Loop, type Round } from './loopData'
import { Failure, label, pathId } from './protocol'
import {
  Back,
  bytes,
  characters,
  Empty,
  Listing,
  Loading,
  Text,
  literal,
  useConfirm,
  useDetailFocus,
  useTask,
  useRead,
  type Screen,
} from './ui'

// MC-515: a plan step's and a changed file's state in words; a state this page does not know shows none.
const stepWords: Partial<Record<string, Word>> = {
  pending: 'stepPending',
  in_progress: 'stepActive',
  completed: 'stepDone',
  cancelled: 'stepCancelled',
}
// A rename shows as `old → new` already.
const fileWords: Partial<Record<string, Word>> = { A: 'fileAdded', M: 'fileModified', D: 'fileDeleted' }
const known = (words: Partial<Record<string, Word>>, token: string) => {
  const key = Object.hasOwn(words, token) ? words[token] : undefined
  return key ? ' · ' + w(key) : ''
}

export function Loops({ screen }: { screen: Screen }) {
  const read = useLoops(screen)
  const { route, go, view } = screen
  const { id, create } = route.section === 'loops' ? route : {}
  const focus = useDetailFocus(read.data?.enabled ? (id ?? (create ? 'new' : undefined)) : undefined)
  if (!read.supported) return <Empty icon="refresh-cw" title={w('unsupported')} />
  if (!read.data) return <Loading {...read} />
  if (!read.data.enabled) return <Empty icon="refresh-cw" title={t('phone.loops.disabled')} />
  const rows = read.data.loops
  const selected = rows.find((row) => row.id === id)
  const allowed = read.control && view.info.access.execute
  const locked = !read.control
    ? w('loopReadonly')
    : !allowed
      ? w('lockedHelp')
      : !view.info.agents.length
        ? w('noAgent')
        : !view.data.workspaces.length
          ? t('loop.ui.noWorkspaceToStart')
          : undefined
  const back = () => go({ section: 'loops' })
  return (
    <div ref={focus.split} className={'split' + (id || create ? ' active' : '')}>
      <Listing>
        <div className="row spread">
          <h2>{t('loop.ui.tab')}</h2>
          <button disabled={!!locked} onClick={() => go({ section: 'loops', create: true })}>
            <Icon name="plus" />
            {w('newLoop')}
          </button>
        </div>
        {locked && <small>{locked}</small>}
        {rows.map((row) => (
          <button
            key={row.id}
            className="item window plain"
            aria-current={row.id === id ? 'true' : undefined}
            onClick={() => go({ section: 'loops', id: row.id })}
          >
            <span className="itemLabel">
              <strong>{row.title || row.goal}</strong>
              <small>
                {row.workspace} · {row.iterations.length} / {row.limits.maxIterations}
              </small>
              <span className={'badge ' + row.state}>{loopStatus(row)}</span>
            </span>
          </button>
        ))}
        {!rows.length && <small>{t('loop.ui.remote.empty')}</small>}
      </Listing>
      <div
        className="detail"
        {...focus.detail}
        aria-label={create ? w('newLoop') : selected ? selected.title || selected.goal : undefined}
      >
        {create && !locked ? (
          <Create screen={screen} back={back} />
        ) : selected ? (
          <Detail key={selected.id} screen={screen} item={selected} allowed={allowed && !read.updating} back={back} />
        ) : (
          <Empty icon="refresh-cw" title={create && locked ? locked : id ? w('gone') : w('loopPick')}>
            {(id || create) && <Back onClick={back} />}
          </Empty>
        )}
      </div>
    </div>
  )
}

const goalLimit = 20_000
type Editor = { screen: Screen; back: () => void }
function Create({ screen, back }: Editor) {
  const { view, desk } = screen
  const [workspaceId, select] = useState(view.data.workspaces[0]?.id)
  const [agent, pick] = useState(view.info.agents[0])
  const [goal, edit] = useState('')
  const [preview, setPreview] = useState<Draft>()
  const task = useTask()
  const workspace = view.data.workspaces.find((item) => item.id === workspaceId)
  const ready = workspace && agent && view.info.agents.includes(agent)
  const hintId = useId()
  const trimmed = goal.trim()
  const error = trimmed.includes('\0')
    ? w('goalNull')
    : [...trimmed].length > goalLimit
      ? t('goalTooLong', { limit: goalLimit.toLocaleString(language) })
      : undefined
  const valid = !!trimmed && !error
  const review = () => {
    if (!ready || !valid) return
    void task.run(async () => {
      const reply = draft.parse(await desk.command(view, '/m1/loops/draft', { workspaceId, goal: trimmed }))
      if (reply.workspaceId !== workspaceId || reply.goal !== trimmed) throw new Failure('protocol')
      setPreview(reply)
    })
  }
  return (
    <div className="editor">
      <div className="row">
        <Back onClick={back} />
        <h2>{w('newLoop')}</h2>
      </div>
      <small>{label(view.host)}</small>
      {preview && ready ? (
        <Review
          screen={screen}
          preview={preview}
          agent={agent}
          workspace={workspace.name}
          back={() => setPreview(undefined)}
        />
      ) : (
        <form
          className="stack panel pad"
          onSubmit={(e) => {
            e.preventDefault()
            review()
          }}
        >
          <label>
            {t('loop.ui.create.workspace')}
            <select value={workspaceId} disabled={task.busy} onChange={(e) => select(e.target.value)}>
              {view.data.workspaces.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
            </select>
          </label>
          <label>
            {w('agent')}
            <select value={agent} disabled={task.busy} onChange={(e) => pick(e.target.value)}>
              {view.info.agents.map((item) => (
                <option key={item}>{item}</option>
              ))}
            </select>
          </label>
          <label>
            {t('loop.ui.create.goal')}
            <textarea
              value={goal}
              aria-invalid={error ? true : undefined}
              aria-describedby={valid ? undefined : hintId}
              disabled={task.busy}
              onChange={(e) => edit(e.target.value)}
              placeholder={t('loop.ui.create.goalPlaceholder')}
            />
          </label>
          {!valid && (
            <small id={hintId} role={error ? 'alert' : undefined}>
              {error ?? t('loop.ui.create.goalRequired')}
            </small>
          )}
          {task.notice}
          <button className="primary" disabled={task.busy || !ready || !valid}>
            {w('draft')}
          </button>
        </form>
      )}
    </div>
  )
}

function Review({
  screen,
  preview,
  agent,
  workspace,
  back,
}: Editor & { preview: Draft; agent: string; workspace: string }) {
  const { view, desk, go } = screen
  const [chosen, choose] = useState(preview.criteria.filter((c) => c.level !== 'L1').map((c) => c.id))
  const [count, iterations] = useState(String(preview.limits.maxIterations))
  const [time, minutes] = useState(String(preview.limits.maxMinutes))
  const [cost, setCost] = useState(String(preview.limits.maxCostUsd))
  const [consumed, consume] = useState(false)
  const task = useTask()
  const limits = { maxIterations: Number(count), maxMinutes: Number(time), maxCostUsd: Number(cost) }
  const inside = (value: number, max: number) => Number.isInteger(value) && value >= 1 && value <= max
  const valid =
    inside(limits.maxIterations, preview.limits.maxIterations) && inside(limits.maxMinutes, preview.limits.maxMinutes)
  const validCost =
    Number.isFinite(limits.maxCostUsd) && limits.maxCostUsd >= 0.1 && limits.maxCostUsd <= preview.limits.maxCostUsd
  const enabled = valid && validCost && chosen.length > 0 && !consumed && !task.busy
  const start = () => {
    if (!enabled) return
    consume(true)
    void task.run(async () => {
      const data = loop.parse(
        await desk.command(view, '/m1/loops/start', {
          workspaceId: preview.workspaceId,
          draftId: preview.id,
          agent,
          goal: preview.goal,
          criteria: chosen,
          limits,
        }),
      )
      if (data.workspaceId !== preview.workspaceId) throw new Failure('protocol')
      await desk.refresh(false)
      if (task.live()) go({ section: 'loops', id: data.id })
    })
  }
  return (
    <section className="stack panel pad">
      <div className="row spread">
        <strong>
          {workspace} · {agent}
        </strong>
        <button disabled={task.busy} onClick={back}>
          {w('editDraft')}
        </button>
      </div>
      <Text>{preview.goal}</Text>
      <h3>{t('loop.ui.criteria.label')}</h3>
      <small>{w('draftPolicy')}</small>
      {preview.criteria.map((c) => (
        <label className="check" key={c.id}>
          <input
            type="checkbox"
            disabled={consumed}
            checked={chosen.includes(c.id)}
            onChange={(e) => choose(e.target.checked ? [...chosen, c.id] : chosen.filter((id) => id !== c.id))}
          />
          <span>
            {c.text} <small>{w('checkLevel', { level: c.level })}</small>
          </span>
        </label>
      ))}
      {!chosen.length && (
        <small role="alert">{preview.criteria.length ? t('loop.ui.create.commandRequired') : w('noChecks')}</small>
      )}
      <h3>{t('loop.ui.create.limits')}</h3>
      <div className="fields">
        <label>
          {t('loop.ui.create.maxIterations')}
          <input
            type="number"
            min="1"
            max={preview.limits.maxIterations}
            value={count}
            disabled={consumed}
            onChange={(e) => iterations(e.target.value)}
          />
          <small>1 – {preview.limits.maxIterations}</small>
        </label>
        <label>
          {t('loop.ui.create.maxMinutes')}
          <input
            type="number"
            min="1"
            max={preview.limits.maxMinutes}
            value={time}
            disabled={consumed}
            onChange={(e) => minutes(e.target.value)}
          />
          <small>1 – {preview.limits.maxMinutes}</small>
        </label>
      </div>
      <small>{t('loop.ui.create.maxMinutesHelp')}</small>
      <label>
        {w('maxCost')}
        <input
          aria-label={w('maxCost')}
          type="number"
          min="0.1"
          max={preview.limits.maxCostUsd}
          step="any"
          value={cost}
          disabled={consumed}
          onChange={(e) => setCost(e.target.value)}
        />
        <small>0.10 – {preview.limits.maxCostUsd} USD</small>
      </label>
      {!validCost && <small role="alert">{w('costRange')}</small>}
      {!valid && <small role="alert">{w('loopLimitError')}</small>}
      {task.notice}
      {consumed && !task.busy && <small>{w('loopDraftAgain')}</small>}
      <button className="primary" disabled={!enabled} onClick={start}>
        {t('loop.ui.startButton')}
      </button>
    </section>
  )
}

function Detail({ screen, item, allowed, back }: Editor & { item: Loop; allowed: boolean }) {
  const { view, go } = screen
  const prefix = '/m1/loops/' + pathId(item.id)
  const read = useRead(screen, prefix + '/rounds', view.data.loopsRevision, rounds)
  const session = view.data.sessions.find((s) => s.id === item.paneId && s.workspaceId === item.workspaceId)
  const pending = session && session.pendingPermissions + session.pendingQuestions > 0
  const metrics = t('loop.ui.stat.iterations') + ' ' + item.iterations.length + ' / ' + item.limits.maxIterations
  return (
    <div className="editor">
      <header className="row">
        <Back onClick={back} />
        <div className="grow">
          <small>{item.workspace}</small>
          <h2>{item.title}</h2>
        </div>
        <span className={'badge ' + item.state}>{loopStatus(item)}</span>
      </header>
      <section className="stack panel pad">
        <Text>{item.goal}</Text>
        <strong>{loopReason(item)}</strong>
        <small>
          {metrics} · {t('loop.ui.stat.cost')} USD {item.costUsd.toFixed(2)} ·{' '}
          {date(item.finishedAt ?? item.startedAt ?? undefined)}
        </small>
        {session && (
          <div className="actions">
            {pending && (
              <button className="primary" onClick={() => go({ section: 'inbox', sessionId: session.id })}>
                {w('viewRequest')}
              </button>
            )}
            <button onClick={() => go({ section: 'workspaces', sessionId: session.id })}>{w('openWindow')}</button>
          </div>
        )}
        {(item.state === 'paused' || item.state === 'running') && (
          <Controls screen={screen} item={item} disabled={!allowed} prefix={prefix} />
        )}
      </section>
      <section className="stack panel pad">
        <h3>{t('loop.ui.criteria.label')}</h3>
        {item.criteria.map((c) => (
          <div key={c.id}>
            <div className="row spread">
              <span>{c.text}</span>
              <span className={'badge ' + c.status}>
                {t('loop.ui.progress.state.' + (c.status === 'pending' ? 'waiting' : c.status))}
              </span>
            </div>
            {c.evidence && <Text>{c.evidence.summary}</Text>}
          </div>
        ))}
      </section>
      {!!item.agentNotes?.length && (
        <section className="panel pad stack">
          <h3>{t('loop.ui.notes.title')}</h3>
          {item.agentNotes.map((n) => (
            <div key={n.id}>
              <small>
                {n.from} · {date(n.at)} · {t(n.delivered ? 'loop.ui.notes.delivered' : 'loop.ui.notes.pending')}
              </small>
              <Text>{n.text}</Text>
            </div>
          ))}
        </section>
      )}
      <h3>{t('loop.ui.round.strip')}</h3>
      {!read.data && <Loading {...read} />}
      {read.data?.live && <Turn item={item} round={read.data.live} />}
      {!item.iterations.length && !read.data?.live && <small>{t('loop.ui.timeline.empty')}</small>}
      {item.iterations
        .slice()
        .reverse()
        .map((row) => {
          const round = row.runId ? read.data?.rounds[row.runId] : undefined
          return (
            <details className="stack panel pad" key={row.n} open={row === item.iterations.at(-1)}>
              <summary>
                {t('loop.ui.iterationNumber', { n: String(row.n) })} · {t('loop.ui.outcome.' + row.outcome)}
              </summary>
              <small>
                {date(row.startedAt)} · {t('loop.ui.iteration.changedFiles', { count: String(row.changedFiles) })} (+
                {row.added} −{row.removed})
              </small>
              {!!row.failed.length && (
                <strong className="danger">
                  {row.failed.map((id) => item.criteria.find((c) => c.id === id)?.text ?? id).join(', ')}
                </strong>
              )}
              {round?.runId === row.runId && round && <Turn item={item} round={round} />}
            </details>
          )
        })}
    </div>
  )
}

function Controls({
  screen,
  item,
  disabled,
  prefix,
}: {
  screen: Screen
  item: Loop
  disabled: boolean
  prefix: string
}) {
  const task = useTask()
  const [note, edit] = useState('')
  const stop = useConfirm<true>(!task.busy)
  const confirm = !!stop.pending
  const size = bytes(note)
  const send = (verb: 'note' | 'stop' | 'pause' | 'resume') => {
    if (disabled || task.busy) return
    stop.close()
    void task.run(async () => {
      const reply = loop.parse(
        await screen.desk.command(screen.view, prefix + '/' + verb, verb === 'note' ? { text: note.trim() } : {}),
      )
      if (reply.id !== item.id) throw new Failure('protocol')
      if (verb === 'note') edit('')
      return 'received'
    })
  }
  const unavailable = task.busy || disabled
  const op = item.state === 'paused' ? 'resume' : 'pause'
  return (
    <>
      <div className="actions">
        <button disabled={unavailable || confirm || item.pausing} onClick={() => send(op)}>
          {t('loop.ui.action.' + op)}
        </button>
        <button className="danger" disabled={unavailable || confirm} onClick={(e) => stop.open(true, e.currentTarget)}>
          {t('loop.ui.action.stop')}
        </button>
      </div>
      {confirm ? (
        <div
          className="inset stack"
          role="group"
          aria-label={t('phone.loops.stopConfirmTitle')}
          onKeyDown={stop.onKeyDown}
        >
          <strong>{t('phone.loops.stopConfirmTitle')}</strong>
          <p>
            {label(screen.view.host)} · {t('phone.loops.stopConfirmBody', { title: item.title })}
          </p>
          <div className="actions">
            <button disabled={unavailable} className="danger" onClick={() => send('stop')}>
              {w('confirm')}
            </button>
            <button autoFocus onClick={stop.close}>
              {w('cancel')}
            </button>
          </div>
        </div>
      ) : (
        <form
          className="stack"
          onSubmit={(e) => {
            e.preventDefault()
            if (note.trim() && size <= 2048) send('note')
          }}
        >
          <label>
            {w('loopNote')}
            <textarea value={note} disabled={unavailable} onChange={(e) => edit(e.target.value)} />
          </label>
          <div className="row spread">
            {/* People count characters; the computer's limit is 2048 bytes, so past it the counter says to shorten. */}
            <small className={size > 2048 ? 'danger' : ''} role={size > 2048 ? 'alert' : undefined}>
              {w('chars', { count: characters(note).toLocaleString(language) })}
              {size > 2048 && ' · ' + w('textTooLong')}
            </small>
            <button disabled={unavailable || !note.trim() || size > 2048 || note.includes('\0')}>
              {t('loop.ui.notes.send')}
            </button>
          </div>
        </form>
      )}
      {task.notice}
    </>
  )
}

function Turn({ item, round }: { item: Loop; round: Round }) {
  return (
    <article className="turnBody stack">
      {round.asked && (
        <details>
          <summary>{t('loop.ui.round.showAsked')}</summary>
          <Text>{round.asked}</Text>
        </details>
      )}
      {!!round.plan.length && (
        <div>
          <h3>{t('loop.ui.round.plan')}</h3>
          <ol>
            {round.plan.map((step, i) => (
              <li key={i}>
                {step.text}
                {known(stepWords, step.status)}
              </li>
            ))}
          </ol>
        </div>
      )}
      {!!round.said.length && (
        <div>
          <h3>{t('loop.ui.round.work')}</h3>
          {round.said.map((line, i) => (
            <Text key={i}>{line.text}</Text>
          ))}
        </div>
      )}
      <div>
        <h3>{t('loop.ui.round.result')}</h3>
        <Text>{round.answer || t(round.live ? 'loop.ui.round.working' : 'loop.ui.round.noAnswer')}</Text>
      </div>
      {round.checks.map((c, i) => (
        <div className="inset" key={i}>
          <strong>{item.criteria.find((row) => row.id === c.id)?.text ?? c.id}</strong>
          <small>
            {t('loop.ui.progress.state.' + (c.passed === undefined ? 'waiting' : c.passed ? 'passed' : 'failed'))} ·{' '}
            {c.durationMs} ms
          </small>
          <Text>{c.summary}</Text>
        </div>
      ))}
      <div className="files stack">
        <h3>{w('changes')}</h3>
        {round.files.map((file, i) => (
          <code key={i} dir="auto">
            {file.oldPath && literal(file.oldPath) + ' → '}
            {literal(file.path)}
            {known(fileWords, file.status)} +{file.added ?? 0} −{file.removed ?? 0}
          </code>
        ))}
        {!round.files.length && (
          <small>{t(round.live ? 'loop.ui.round.noChangesYet' : 'loop.ui.round.noChanges')}</small>
        )}
        {round.more > 0 && <small>{t('loop.ui.round.filesNotListed', { count: String(round.more) })}</small>}
      </div>
    </article>
  )
}
