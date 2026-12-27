import { Component, lazy, memo, Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { workText } from '../../mobile/src/api/my-work'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import { stillFlow } from './away'
import { flow, flowWords, type Flow } from './flowData'
import { date, language, t, w, type Word } from './i18n'
import { detailWork } from './inboxWork'
import { pathId, type Session } from './protocol'
import { detail, page, type Detail, type Page } from './sessions'
import { Back, Loading, Status, Text, literal, needsYou, useRead, useTask, type Screen } from './ui'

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
  const away = view.kind === 'stored'
  // Keep the transcript and draft while a link or revision changes. Only its fresh detail may offer a decision.
  const decisions = data && !read.updating && (data.permissions.length || data.hostOnly || data.session.hostOnly)
    ? detailWork(data, view.info.access.respond)
    : undefined
  const checking = read.updating && !!(needsYou(session) || data?.permissions.length || data?.hostOnly)
  // A computer that sends the flow shows it first; a pane it has none for (not an agent's) keeps the conversation.
  const [mode, setMode] = useState<'flow' | 'chat'>('flow')
  const [noFlow, setNoFlow] = useState<string>()
  const [broken, setBroken] = useState(false)
  const offered = view.info.capabilities.includes('flow') && noFlow !== session.id && !broken
  // The computer makes the timeline only for the view that shows it, so the view chosen here is asked for (MC-538). Without a
  // choice it sends the view the pane has there. An older computer knows no other: the switch is away when it sent no timeline.
  const views = view.info.capabilities.includes('flowTimeline')
  const [look, setLook] = useState<string>()
  const flowPath = path + '/mighty' + (views && look ? '?view=' + (look === 'timeline' ? 'timeline' : 'diagram') : '')
  // The whole diagram comes again for each read: while the pane keeps moving, at most one every few seconds (MC-514).
  const flowRead = useRead(screen, offered && mode === 'flow' ? flowPath : undefined, session.revision, flow, FLOW_EVERY)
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
  // MC-546: without a link, a pane whose flow was not stored opens on its conversation. Asked for, the flow says so itself.
  const asked = useRef(false)
  const { missing } = flowRead
  useEffect(() => {
    if (missing && !asked.current) setMode('chat')
  }, [missing])
  const shown = offered && !gone ? mode : 'chat'
  const fresh = flowRead.data?.session.id === session.id ? flowRead.data : undefined
  // The reply shown stays while the other view's is on its way.
  const last = useRef<{ key: string; reply: Flow }>(undefined)
  const flowKey = session.id + '/' + view.visit
  useEffect(() => {
    if (fresh) last.current = { key: flowKey, reply: fresh }
  }, [fresh, flowKey])
  const kept = look && (!flowRead.error || missing) && last.current?.key === flowKey ? last.current.reply : undefined
  const latest = fresh ?? kept
  const reply = useMemo(() => (latest && away ? stillFlow(latest) : latest), [latest, away])
  // The frame says when the computer last answered; this pane may have been opened longer ago.
  const at = away ? (shown === 'flow' ? flowRead.at : read.at) : undefined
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
              <button key={choice} type="button" aria-pressed={shown === choice} onClick={() => {
                  asked.current = true
                  setMode(choice)
                }}>
                <Icon name={choice === 'flow' ? 'share-2' : 'message-square'} size={14} />
                {w(choice === 'flow' ? 'flowView' : 'chatView')}
              </button>
            ))}
          </div>
        )}
        <Status status={session.status} pending={decisions?.work.requests ?? 0} checking={checking} />
      </header>
      {away && at !== undefined && view.at - at > 60_000 && <small className="trimmed">{t('web.client.receivedAt', { time: date(at) })}</small>}
      {decisions && <Notices screen={screen} sessionId={session.id} {...decisions} />}
      {shown === 'flow' ? (
        <>
          {reply ? (
            <>
              {reply.trimmed > 0 && (
                <small className="trimmed">{t('flowTrimmed', { count: String(reply.trimmed) })}</small>
              )}
              <FlowBoundary failed={() => setBroken(true)}>
                <Suspense fallback={<Loading />}>
                  <FlowView
                    paneId={session.id}
                    reply={reply}
                    language={language}
                    onLook={setLook}
                    fixed={(!views || away) && !reply.mighty.timeline}
                    key={flowKey}
                  />
                </Suspense>
              </FlowBoundary>
            </>
          ) : (
            <Loading error={flowRead.error ?? (flowRead.data ? 'protocol' : undefined)} retry={flowRead.retry} absent={flowRead.absent} />
          )}
        </>
      ) : data ? (
        <>
          {broken && <small role="status">{w('flowUnavailable')}</small>}
          <Transcript screen={screen} path={path} data={data} key={view.refresh} />
        </>
      ) : (
        <Loading error={read.error ?? (read.data ? 'protocol' : undefined)} retry={read.retry} absent={read.absent} />
      )}
      <Composer screen={screen} data={data} path={path} />
    </article>
  )
}

/** What waits on the pane above either view: a request to answer, and a pane only the computer can show. */
function Notices({ screen: { go }, sessionId, first, work }: { screen: Screen; sessionId: string } & ReturnType<typeof detailWork>) {
  const text = workText(t)
  return (
    <div className="attention row spread">
      {!first && <Icon name="monitor" />}
      <div className="grow">
        {first && (
          <>
            <strong>{text.breakdown(work)}</strong>
            <small>{first.title}</small>
          </>
        )}
        {work.computer > 0 && <strong>{text.computer(work.computer)}</strong>}
        {!first && <small>{w('hostOnly')}</small>}
      </div>
      {first && (
        <button onClick={() => go({ section: 'inbox', sessionId, request: { id: first.id, runId: first.runId } })}>
          {w('viewRequest')}
          <Icon name="chevron-right" />
        </button>
      )}
    </div>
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
            <button onClick={earlier} disabled={task.busy || view.kind === 'stored'}>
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
      </div>
    </>
  )
}

type Box = typeof import('./DeskComposer').DeskComposer
// The desktop's input box, its looks and its words come in files of their own, once for the page.
let box: Box | undefined
const loadBox = async () => {
  const [file] = await Promise.all([import('./DeskComposer'), import('./deskWords').then((words) => words.loadDeskWords())])
  return (box = file.DeskComposer)
}

/** The input box. When its file cannot be fetched the page and the draft (kept on the desk) stay, and it can be asked for again. */
function Composer({ screen, data, path }: { screen: Screen; data?: Detail; path: string }) {
  const [Loaded, show] = useState<Box | undefined>(() => box)
  const [failed, setFailed] = useState(false)
  const [attempt, retry] = useState(0)
  useEffect(() => {
    if (Loaded) return
    let live = true
    setFailed(false)
    loadBox().then(
      (file) => live && show(() => file),
      () => live && setFailed(true),
    )
    return () => {
      live = false
    }
  }, [Loaded, attempt])
  // Without the pane's own reply (a failed read) the box is away and nothing is sent; a request under way still ends here.
  const last = useRef(data)
  if (data) last.current = data
  if (Loaded && last.current) return <Loaded screen={screen} data={last.current} path={path} shown={!!data} />
  if (!failed || !data) return null
  return (
    <footer className="row strip">
      <small role="alert">{w('screenUnavailable')}</small>
      <button onClick={() => retry((n) => n + 1)}>{w('tryAgain')}</button>
    </footer>
  )
}
