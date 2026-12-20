import { memo, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import { date, w } from './i18n'
import { Failure, label, pathId, type Session } from './protocol'
import { detail, page, stopped, submitted, type Detail, type Page } from './sessions'
import { Back, Loading, Status, Text, literal, bytes, useDraft, useRead, useTask, type Screen } from './ui'

type Props = { screen: Screen; session: Session; source: string; back: () => void }
export function Conversation({ screen, session, source, back }: Props) {
  const path = '/m1/sessions/' + pathId(session.id)
  const read = useRead(screen, path, session.revision, detail)
  const data = read.data?.session.id === session.id ? read.data : undefined
  const { view } = screen
  return (
    <article className="conversation">
      <header className="row strip">
        <Back onClick={back} />
        <div className="grow">
          <small>
            {source} · {session.provider}
          </small>
          <h2>{session.title || session.provider}</h2>
        </div>
        <Status session={session} />
      </header>
      {data ? (
        <Transcript screen={screen} path={path} data={data} key={view.refresh} />
      ) : (
        <Loading error={read.error ?? (read.data ? 'protocol' : undefined)} retry={read.retry} />
      )}
      <Composer screen={screen} session={data?.session} path={path} />
    </article>
  )
}

// The host keeps 400 entries but sends only the latest 80 in a detail update.
const historyLimit = 400
function timeline(entries: Page['entries'], hasMore: boolean): Page {
  const unique = [...new Map(entries.map((entry) => [entry.id, entry])).values()]
  return { entries: unique.slice(-historyLimit), hasMore: hasMore && unique.length < historyLimit }
}

// Each host snapshot contains fresh objects. Pass the individual fields so unchanged turns compare equal.
const Turn = memo(function Turn({ kind, text, timestamp, provider }: Page['entries'][number] & { provider: string }) {
  const speaker =
    kind === 'user' ? w('you') : kind === 'assistant' ? provider : kind === 'error' ? w('error') : w('system')
  return (
    <section className={'turn ' + (kind === 'user' ? 'mine' : kind === 'error' ? 'danger' : '')}>
      <header className="row">
        <strong>{speaker}</strong>
        <small>{date(timestamp)}</small>
      </header>
      <Text>{text}</Text>
    </section>
  )
})

const Turns = memo(function Turns({ entries, provider }: { entries: Page['entries']; provider: string }) {
  return entries.map((entry) => <Turn key={entry.id} {...entry} provider={provider} />)
})

function Transcript({ screen, data, path }: { screen: Screen; data: Detail; path: string }) {
  const { view, desk, go } = screen
  const [history, show] = useState(() => timeline(data.entries, data.hasOlder))
  const { entries, hasMore } = history
  const before = hasMore ? entries[0]?.id : undefined
  const cursor = useRef(before)
  const scroll = useRef<HTMLDivElement>(null)
  const follow = useRef(true)
  const shift = useRef<number | undefined>(undefined)
  const task = useTask()
  useLayoutEffect(() => {
    show((current) => {
      // Only join windows that overlap. A complete or disjoint snapshot starts fresh.
      const start = data.hasOlder ? current.entries.findIndex((entry) => entry.id === data.entries[0]?.id) : -1
      if (start < 0) return timeline(data.entries, data.hasOlder)
      return timeline([...current.entries.slice(0, start), ...data.entries], current.hasMore)
    })
  }, [data])
  useLayoutEffect(() => {
    cursor.current = before
    const element = scroll.current
    if (!element) return
    if (shift.current !== undefined) {
      element.scrollTop = element.scrollHeight - shift.current
      shift.current = undefined
    } else if (follow.current) element.scrollTop = element.scrollHeight
  }, [history, before])
  function earlier() {
    if (!before) return
    void task.run(async () => {
      const pageData = await desk.read(view, path + '/entries?before=' + pathId(before) + '&limit=50', page)
      if (cursor.current !== before) return
      const element = scroll.current
      if (element) shift.current = element.scrollHeight - element.scrollTop
      show((current) =>
        timeline([...pageData.entries, ...current.entries], pageData.hasMore && pageData.entries.length > 0),
      )
    })
  }
  return (
    <>
      {data.hostOnly && (
        <p className="row attention">
          <Icon name="monitor" />
          {w('hostOnly')}
        </p>
      )}
      {data.permissions.length > 0 && (
        <div className="attention row spread">
          <div className="grow">
            <strong>
              {w('asking')} · {data.permissions.length}
            </strong>
            <small>{data.permissions[0]?.title}</small>
          </div>
          <button
            onClick={() => go({ section: 'inbox', sessionId: data.session.id, requestId: data.permissions[0]?.id })}
          >
            {w('viewRequest')}
            <Icon name="chevron-right" />
          </button>
        </div>
      )}
      <div
        ref={scroll}
        className="transcript"
        onScroll={(e) => {
          const box = e.currentTarget
          follow.current = box.scrollHeight - box.scrollTop - box.clientHeight < 70
        }}
      >
        {before && (
          <div className="center">
            <button onClick={earlier} disabled={task.busy}>
              {w('older')}
            </button>
            {task.notice}
          </div>
        )}
        <Turns entries={entries} provider={data.session.provider} />
        {!entries.length && <p className="muted">{w('noResults')}</p>}
        {data.changes.length > 0 && (
          <details className="files">
            <summary>
              {w('changes')} · {data.changes.length}
            </summary>
            <small>{w('changesHelp')}</small>
            {data.changes.map((file) => (
              <code key={file} className="row">
                <Icon name="file" />
                <bdi>{literal(file)}</bdi>
              </code>
            ))}
          </details>
        )}
        {data.queued.length > 0 && (
          <details open className="files">
            <summary>
              {w('queued')} · {data.queued.length}
            </summary>
            <ol>
              {data.queued.map((item) => (
                <li key={item.id}>
                  <Text>{item.text}</Text>
                </li>
              ))}
            </ol>
          </details>
        )}
      </div>
    </>
  )
}

function Composer({ screen, session, path }: { screen: Screen; session?: Session; path: string }) {
  const draft = useDraft(screen, path + '/submit')
  const { text } = draft
  const [confirm, setConfirm] = useState(false)
  const stopButton = useRef<HTMLButtonElement>(null)
  const restoreStopFocus = useRef(false)
  const task = useTask()
  const { view, desk } = screen
  const running = session?.status === 'running'
  const large = bytes(text) > 32768
  const allowed = view.info.access.execute
  useEffect(() => {
    if (!running) setConfirm(false)
  }, [running])
  function cancelStop() {
    restoreStopFocus.current = true
    setConfirm(false)
  }
  useLayoutEffect(() => {
    if (restoreStopFocus.current) {
      restoreStopFocus.current = false
      stopButton.current?.focus()
    }
  }, [confirm])
  // Keep the draft and submission lock in this window while a failed read is retried or the computer reconnects.
  if (!session) return null
  if (!allowed)
    return (
      <footer className="strip">
        <small>{w('lockedHelp')}</small>
      </footer>
    )
  return (
    <form
      className="composer stack"
      onKeyDown={(event) => {
        if (confirm && event.key === 'Escape' && !event.nativeEvent.isComposing) {
          event.preventDefault()
          cancelStop()
        }
      }}
      onSubmit={(e) => {
        e.preventDefault()
        if (!text.trim() || large || confirm || draft.waiting) return
        void task.run(async () => {
          let reply: unknown
          try {
            reply = await desk.command(view, path + '/submit', { text })
          } catch (error) {
            draft.hold(error)
            throw error
          }
          const result = submitted.parse(reply)
          draft.edit('')
          return result.accepted === 'queued' ? 'taskQueued' : 'taskAccepted'
        })
      }}
    >
      <textarea
        value={text}
        disabled={task.busy || draft.waiting}
        aria-label={w('yourTask')}
        placeholder={w('yourTask')}
        rows={2}
        onChange={(e) => {
          task.clear()
          draft.edit(e.target.value)
        }}
      />
      {large && <small role="alert">{w('tooLong')}</small>}
      {task.notice}
      {draft.notice}
      <div className="row spread">
        <small>{label(view.host)}</small>
        {confirm && running ? (
          <div key="stop-confirmation" className="actions" role="group" aria-label={w('stopHelp')}>
            <strong>{w('stopHelp')}</strong>
            <button type="button" autoFocus disabled={task.busy} onClick={cancelStop}>
              {w('cancel')}
            </button>
            <button
              type="button"
              className="danger"
              disabled={task.busy}
              onClick={() =>
                void task.run(async () => {
                  setConfirm(false)
                  if (!stopped.parse(await desk.command(view, path + '/stop', {})).stopped) throw new Failure('gone')
                  return 'taskStopped'
                })
              }
            >
              {w('confirm')}
            </button>
          </div>
        ) : (
          <div className="actions">
            {running && (
              <button
                ref={stopButton}
                type="button"
                className="danger"
                disabled={task.busy}
                onClick={() => setConfirm(true)}
              >
                <Icon name="square" size={13} />
                {w('stop')}
              </button>
            )}
            <button className="primary" type="submit" disabled={task.busy || draft.waiting || !text.trim() || large}>
              <Icon name={running ? 'list-plus' : 'arrow-up'} size={17} />
              {w(running ? 'enqueue' : 'send')}
            </button>
          </div>
        )}
      </div>
    </form>
  )
}
