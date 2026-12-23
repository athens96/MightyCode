import { Component, lazy, memo, Suspense, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import { flow, flowWords } from './flowData'
import { date, language, t, w, type Word } from './i18n'
import { Failure, label, pathId, type Session } from './protocol'
import { detail, page, stopped, submitted, type Detail, type PaneSettings, type Page } from './sessions'
import { Back, Loading, Status, Text, literal, bytes, useDraft, useRead, useTask, type Screen } from './ui'

// The desktop's Mighty view, loaded the first time a flow is shown.
const loadFlow = () => import('./Flow')
const FlowView = lazy(loadFlow)
export const FLOW_EVERY = 3000

/**
 * The flow's code comes in its own file. When that file cannot be fetched (an update replaced it, or the network dropped) or the
 * view fails, the conversation is shown instead and the page, the composer and its draft stay.
 */
class FlowBoundary extends Component<{ failed: () => void; children: ReactNode }, { failed: boolean }> {
  override state = { failed: false }
  static getDerivedStateFromError() {
    return { failed: true }
  }
  override componentDidCatch() {
    this.props.failed()
  }
  override render() {
    return this.state.failed ? null : this.props.children
  }
}

type Props = { screen: Screen; session: Session; source: string; back: () => void }
export function Conversation({ screen, session, source, back }: Props) {
  const path = '/m1/sessions/' + pathId(session.id)
  const read = useRead(screen, path, session.revision, detail)
  const data = read.data?.session.id === session.id ? read.data : undefined
  const { view } = screen
  // A computer that sends the flow shows it first; a pane it has none for (not an agent's) keeps the conversation.
  const [mode, setMode] = useState<'flow' | 'chat'>('flow')
  const [noFlow, setNoFlow] = useState<string>()
  const [broken, setBroken] = useState(false)
  const offered = view.info.capabilities.includes('flow') && noFlow !== session.id && !broken
  // The whole diagram comes again for each read: while the pane keeps moving, at most one every few seconds (MC-514).
  const flowRead = useRead(screen, offered && mode === 'flow' ? path + '/mighty' : undefined, session.revision, flow, FLOW_EVERY)
  const gone = flowRead.error === 'gone'
  // The view's code and words load while its reply is on the way, not after it (MC-514). A failure shows when the view mounts.
  useEffect(() => {
    if (!offered) return
    void loadFlow().catch(() => {})
    void flowWords(language).catch(() => {})
  }, [offered])
  useEffect(() => {
    if (gone) setNoFlow(session.id)
  }, [gone, session.id])
  const shown = offered && !gone ? mode : 'chat'
  const reply = flowRead.data?.session.id === session.id ? flowRead.data : undefined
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
        {offered && !gone && (
          <div className="segmented" role="group" aria-label={w('viewSwitch')}>
            {(['flow', 'chat'] as const).map((choice) => (
              <button key={choice} type="button" aria-pressed={shown === choice} onClick={() => setMode(choice)}>
                <Icon name={choice === 'flow' ? 'share-2' : 'message-square'} size={14} />
                {w(choice === 'flow' ? 'flowView' : 'chatView')}
              </button>
            ))}
          </div>
        )}
        <Status session={session} />
      </header>
      {shown === 'flow' ? (
        <>
          {data && <Notices screen={screen} data={data} />}
          {reply ? (
            <>
              {reply.trimmed > 0 && (
                <small className="trimmed">{t('flowTrimmed', { count: String(reply.trimmed) })}</small>
              )}
              <FlowBoundary failed={() => setBroken(true)}>
                <Suspense fallback={<Loading />}>
                  <FlowView paneId={session.id} reply={reply} language={language} key={session.id + '/' + view.epoch} />
                </Suspense>
              </FlowBoundary>
            </>
          ) : (
            <Loading error={flowRead.error ?? (flowRead.data ? 'protocol' : undefined)} retry={flowRead.retry} />
          )}
        </>
      ) : data ? (
        <>
          {broken && <small role="status">{w('flowUnavailable')}</small>}
          <Transcript screen={screen} path={path} data={data} key={view.refresh} />
        </>
      ) : (
        <Loading error={read.error ?? (read.data ? 'protocol' : undefined)} retry={read.retry} />
      )}
      {data?.settings && <Settings screen={screen} path={path} settings={data.settings} session={data.session} />}
      <Composer screen={screen} session={data?.session} path={path} />
    </article>
  )
}

/**
 * MC-506: the pane's model and permission mode, for a browser the computer lets change them. The computer sends every mode but full
 * access; a pane already in full access shows it, and only the desktop can change it from there.
 */
function Settings({ screen, path, settings, session }: { screen: Screen; path: string; settings: PaneSettings; session: Session }) {
  const task = useTask()
  const { view, desk } = screen
  if (!view.info.access.settings || !view.info.access.execute) return null
  const running = session.status === 'running'
  // A pane in full access stays the desktop's to change, whatever an older host says about `editable`.
  const fullAccess = settings.permissionMode === 'fullAccess'
  // A 409 means the pane started working (or changed on the desktop) before this view caught up: say so, not "gone".
  const [busyPane, setBusyPane] = useState(false)
  const locked = task.busy || running || fullAccess || !settings.editable
  const change = (input: { model: string } | { permissionMode: string }) =>
    void task.run(async () => {
      setBusyPane(false)
      try {
        await desk.command(view, path + '/settings', input)
      } catch (error) {
        if (!(error instanceof Failure && error.status === 409)) throw error
        setBusyPane(true)
        return
      }
      return 'settingsChanged'
    })
  const choices = (list: PaneSettings['options']['models'], current: string) => (
    <>
      {!list.some((option) => option.id === current) && (
        <option value={current} disabled>
          {current === 'fullAccess' ? w('fullAccessDesktop') : current}
        </option>
      )}
      {list.map((option) => (
        <option key={option.id} value={option.id}>
          {option.label}
        </option>
      ))}
    </>
  )
  return (
    <section className="pane-settings strip" aria-label={w('paneSettings')}>
      <label>
        <small>{w('model')}</small>
        <select value={settings.model} disabled={locked} onChange={(e) => change({ model: e.target.value })}>
          {choices(settings.options.models, settings.model)}
        </select>
      </label>
      <label>
        <small>{w('permission')}</small>
        <select
          value={settings.permissionMode}
          disabled={locked}
          onChange={(e) => change({ permissionMode: e.target.value })}
        >
          {choices(settings.options.permissionModes, settings.permissionMode)}
        </select>
      </label>
      {!fullAccess && (running || !settings.editable || busyPane) && (
        <small role={busyPane ? 'alert' : undefined}>{w('settingsWhileRunning')}</small>
      )}
      {task.notice}
    </section>
  )
}

/** What waits on the pane above either view: a request to answer, and a pane only the computer can show. */
function Notices({ screen: { go }, data }: { screen: Screen; data: Detail }) {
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
    </>
  )
}

// The host keeps 400 entries but sends only the latest 80 in a detail update.
const historyLimit = 400
function timeline(entries: Page['entries'], hasMore: boolean): Page {
  const unique = [...new Map(entries.map((entry) => [entry.id, entry])).values()]
  return { entries: unique.slice(-historyLimit), hasMore: hasMore && unique.length < historyLimit }
}

// MC-523: where a request was sent from, in the page's own words.
const sources: Readonly<Record<string, Word>> = {
  desktop: 'fromDesktop',
  phone: 'fromPhone',
  web: 'fromWeb',
  computer: 'fromComputer',
  cli: 'fromCli',
  messenger: 'fromMessenger',
  bot: 'fromBot',
  automation: 'fromAutomation',
  loop: 'fromLoop',
  agent: 'fromAgent',
}
function sentFrom(kind: string | undefined, name: string | undefined) {
  const word = kind !== undefined && Object.hasOwn(sources, kind) ? sources[kind] : undefined
  return word && (name ? w(word) + ' · ' + name : w(word))
}

// Each host snapshot contains fresh objects. Pass the individual fields so unchanged turns compare equal.
type TurnProps = Pick<Page['entries'][number], 'kind' | 'text' | 'timestamp'> & {
  provider: string
  from?: string | undefined
  device?: string | undefined
}
const Turn = memo(function Turn({ kind, text, timestamp, provider, from, device }: TurnProps) {
  const place = sentFrom(from, device)
  const speaker =
    kind === 'user' ? w('you') : kind === 'assistant' ? provider : kind === 'error' ? w('error') : w('system')
  return (
    <section className={'turn ' + (kind === 'user' ? 'mine' : kind === 'error' ? 'danger' : '')}>
      <header className="row">
        <strong>{speaker}</strong>
        <small className="sent">
          {place && <span title={w('sentFrom', { source: place })}>{place} · </span>}
          {date(timestamp)}
        </small>
      </header>
      <Text>{text}</Text>
    </section>
  )
})

const Turns = memo(function Turns({ entries, provider }: { entries: Page['entries']; provider: string }) {
  return entries.map(({ id, kind, text, timestamp, source }) => (
    <Turn
      key={id}
      kind={kind}
      text={text}
      timestamp={timestamp}
      provider={provider}
      from={source?.kind}
      device={source?.name}
    />
  ))
})

function Transcript({ screen, data, path }: { screen: Screen; data: Detail; path: string }) {
  const { view, desk } = screen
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
      <Notices screen={screen} data={data} />
      <div
        ref={scroll}
        className="transcript"
        // MC-515: new turns are read out as they arrive, older ones are not.
        role="log"
        aria-label={w('chatView')}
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
  const field = useRef<HTMLTextAreaElement>(null)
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
        // Send is disabled while sending; focus waits in the text, which only reads until the computer answers (MC-515).
        field.current?.focus()
        void task.run(async () => {
          const reply = await draft.send(() => desk.command(view, path + '/submit', { text }))
          if (reply === undefined) return
          const result = submitted.parse(reply)
          draft.edit('')
          return result.accepted === 'queued' ? 'taskQueued' : 'taskAccepted'
        })
      }}
    >
      <textarea
        ref={field}
        value={text}
        readOnly={task.busy || draft.waiting}
        aria-busy={task.busy || undefined}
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
