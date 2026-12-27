import { useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type ReactNode, type RefObject } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import logo from '../../native/windows/web/src/assets/app-icon.png'
import { date, t, w } from './i18n'
import { label, type Computer } from './protocol'
import { useBots } from './botData'
import { useLoops } from './loopData'
import { chosen, useAnswered, type Route, type Screen } from './ui'
import type { Away, Desk, Shown } from './desk'
import { pageUpdates, startScreen } from './update'

declare const __WEB_BUILD__: string
declare const __WEB_VERSION__: string
// Language files load after this module. Read the titles when the connected view renders.
const sections = {
  workspaces: () => t('sidebar.workspacesHeader'),
  bots: () => t('phone.tabs.bots'),
  loops: () => t('loop.ui.tab'),
  inbox: () => w('inbox'),
}
/** The page's name in the tab and history, after the screen's own (MC-515). */
const pageName = () => 'Mighty Code · ' + w('web')
interface Props {
  desk: Desk
  computers: Computer[]
  start: ReactNode
  content(screen: Screen): ReactNode
  sidebar?(screen: Screen): ReactNode
  /** The administrator's screen (MC-509), given only to an administrator's account. */
  manage?: (close: () => void) => ReactNode
}

export function Shell({ desk, computers, start, content, sidebar, manage }: Props) {
  useEffect(desk.watch, [desk])
  const view = useSyncExternalStore(desk.subscribe, desk.snapshot)
  const [managing, setManaging] = useState(false)
  const [folded, fold] = useState(() => desk.folded.sidebar)
  const admin = !!manage
  useEffect(() => {
    if (!admin) setManaging(false)
  }, [admin])
  const close = useCallback(() => setManaging(false), [])
  const host = view.kind === 'start' ? undefined : view.host
  // MC-546: a computer's screens stand without a link too, with what it last sent.
  const framed = view.kind === 'online' || view.kind === 'stored' ? view : undefined
  const link = view.kind === 'stored' ? view.link.kind : view.kind
  // MC-537: the computer ends the link when its access changes. A computer the page still knows can be joined again at once; a
  // one-time link is over (App.tsx forgets it).
  const again =
    view.kind === 'error' &&
    (['offline', 'busy', 'timeout', 'slow', 'authOffline'].includes(view.problem) ||
      (view.problem === 'revoked' && computers.some((c) => c.serverId === view.host.serverId)))
  const list = host && !computers.some((c) => c.serverId === host.serverId) ? [...computers, host] : computers
  useLayoutEffect(() => {
    if (managing && admin) return
    startScreen.desk = desk
    return () => {
      startScreen.desk = undefined
    }
  }, [desk, managing, admin])
  useEffect(() => pageUpdates.watch(), [])
  const latest = useSyncExternalStore(pageUpdates.subscribe, pageUpdates.latest, pageUpdates.latest)
  // A connected computer's screens name themselves (WorkspaceFrame).
  const hostName = host && label(host)
  useEffect(() => {
    if (managing) document.title = w('manage') + ' · ' + pageName()
    else if (!framed) document.title = hostName ? hostName + ' · ' + pageName() : pageName()
  }, [managing, !framed, hostName])
  return (
    <>
      <header className="top">
        {framed && !managing && (
          <button
            className="plain iconBtn fold"
            aria-expanded={!folded}
            aria-controls="sidebar"
            aria-label={w(folded ? 'expandMenu' : 'collapseMenu')}
            title={w(folded ? 'expandMenu' : 'collapseMenu')}
            onClick={() => fold((desk.folded.sidebar = !folded))}
          >
            <Icon name="panel-left" size={18} />
          </button>
        )}
        <button
          className="brand plain"
          onClick={() => {
            setManaging(false)
            desk.disconnect()
          }}
          title={w('version') + ' ' + __WEB_BUILD__}
        >
          <img src={logo} width="31" height="31" alt="" /> Mighty Code{' '}
          <small>
            {w('web')} <span className="version">{__WEB_VERSION__}</span>
          </small>
        </button>
        {list.length > 0 && (
          <div className="hosts">
            <Icon name="monitor" size={17} />
            <select
              aria-label={w('choose')}
              value={host?.serverId ?? ''}
              onChange={(e) => {
                setManaging(false)
                const computer = list.find((c) => c.serverId === e.target.value)
                if (computer) void desk.select(computer)
                else desk.disconnect()
              }}
            >
              <option value="">{w('add')}</option>
              {list.map((c) => (
                <option key={c.serverId} value={c.serverId}>
                  {label(c)}
                </option>
              ))}
            </select>
          </div>
        )}
        {manage && (
          <button
            className="plain manageBtn"
            aria-pressed={managing}
            // The label hides on a narrow screen; the button keeps its name (MC-515).
            aria-label={w('manage')}
            title={w('manage')}
            onClick={() => setManaging(!managing)}
          >
            <Icon name="users" size={17} />
            <span className="label">{w('manage')}</span>
          </button>
        )}
        {host && (
          <div className="status" role="status">
            <span className={'dot ' + link} />
            {link === 'online'
              ? t('settings.mobileRemote.connectedBadge')
              : link === 'error'
                ? w('disconnected')
                : link === 'pending'
                  ? w('pendingShort')
                  : w('loading')}
          </div>
        )}
        {host && (
          <button
            className="plain iconBtn"
            aria-label={w('disconnect')}
            title={w('disconnect')}
            onClick={desk.disconnect}
          >
            <Icon name="x" size={18} />
          </button>
        )}
      </header>
      {latest && (
        <div className="update row spread" role="status">
          <span>
            <Icon name="refresh-cw" size={16} />
            <strong>{w('updateReady')}</strong>
            {view.kind !== 'start' && <small>{w('updateHint')}</small>}
          </span>
          <button className="primary" onClick={() => location.reload()}>
            {w('updateNow')}
          </button>
        </div>
      )}
      {managing && manage ? (
        <main className="managePage">{manage(close)}</main>
      ) : view.kind === 'start' ? (
        <main className="welcome">
          <section className="intro">
            <span className="eyebrow">
              <Icon name="shield" size={16} />
              {w('private')}
            </span>
            <h1>{w('first')}</h1>
            <p>{w('intro')}</p>
            <ol>
              <li>{w('setup')}</li>
              <li>{w('linkHow')}</li>
              <li>{w('approval')}</li>
            </ol>
            <small>
              {w('web')} {__WEB_BUILD__}
            </small>
          </section>
          <section className="panel setup">
            {computers.length > 0 && (
              <>
                <h2>{w('choose')}</h2>
                {computers.map((c) => (
                  <button className="item" key={c.serverId} onClick={() => void desk.select(c)}>
                    <Icon name="monitor" size={21} />
                    <span>
                      {label(c)}
                      <small>
                        {w('lastSeen')} · {date(c.lastSeen)}
                      </small>
                    </span>
                    <Icon name="chevron-right" />
                  </button>
                ))}
              </>
            )}
            {start}
          </section>
        </main>
      ) : view.kind === 'online' || view.kind === 'stored' ? (
        <WorkspaceFrame key={view.visit} view={view} desk={desk} content={content} sidebar={sidebar} folded={folded} />
      ) : (
        <main className="empty">
          <Icon name={view.kind === 'error' ? 'monitor-x' : 'hourglass'} size={35} />
          <h1>{label(view.host)}</h1>
          {/* The header's status already announces waiting and connecting; a problem is an alert here (MC-515). */}
          <p role={view.kind === 'error' ? 'alert' : undefined}>
            {view.kind === 'error' ? w(view.problem) : w(view.kind === 'pending' && view.phone ? 'pendingPhone' : view.kind)}
          </p>
          <small>
            {w('lastSeen')} · {date(view.host.lastSeen)}
          </small>
          {view.kind === 'error' && (
            <small>
              {w('diagnostic')}{' '}
              <code>
                {view.stage} / {view.problem}
              </code>{' '}
              · {__WEB_BUILD__}
            </small>
          )}
          {view.kind === 'error' && view.unconfirmed && <p role="alert">{w('unknown')}</p>}
          <div className="actions">
            {again && (
              <button className="primary" onClick={() => void desk.select(view.host)}>
                {w('reconnect')}
              </button>
            )}
            <button onClick={desk.disconnect}>{t('phone.questionnaire.back')}</button>
          </div>
        </main>
      )}
    </>
  )
}

function WorkspaceFrame({ view, desk, content, sidebar, folded }: Pick<Props, 'desk' | 'content' | 'sidebar'> & { view: Shown; folded: boolean }) {
  // A reconnect to the same computer returns to the screen it left, where useDraft keeps the text.
  const serverId = view.host.serverId
  const [route, show] = useState<Route>(() => desk.routes.get(serverId) ?? { section: 'workspaces' })
  const go = useCallback(
    (next: Route) => {
      desk.routes.set(serverId, next)
      show(next)
    },
    [desk, serverId],
  )
  // The sidebar counts the bots and loops on every screen, so the frame reads them once for all of them.
  const read: Screen = { view, desk, route, go, answers: useAnswered(view), botAnswers: useAnswered(view) }
  const bots = useBots(read)
  const loops = useLoops(read)
  const screen = { ...read, bots, loops }
  const { section } = route
  const hostName = label(view.host)
  useEffect(() => {
    document.title = [sections[section](), hostName, pageName()].join(' · ')
  }, [section, hostName])
  const side = useRef<HTMLElement>(null)
  useRowFocus(route, side)
  return (
    <main className={'frame' + (view.kind === 'stored' ? ' away' : '') + (folded ? ' folded' : '') + (chosen(route) ? ' active' : '')}>
      {view.kind === 'stored' && <AwayNotice view={view} desk={desk} />}
      <aside ref={side} id="sidebar" className="side" aria-label={w('nav')}>
        {sidebar?.(screen)}
      </aside>
      <div className="page">
        <h1 className="sr-only">{sections[section]() + ' · ' + hostName}</h1>
        {view.kind === 'online' && <ReceiptList view={view} desk={desk} go={go} />}
        <section key={section} className="screen">
          {content(screen)}
        </section>
      </div>
    </main>
  )
}

/** MC-546: that these screens are what the computer last sent, from when, and where the link stands. */
function AwayNotice({ view: { at, host, link, unconfirmed }, desk }: { view: Away; desk: Desk }) {
  const strip = useRef<HTMLDivElement>(null)
  return (
    <div className="awayNotice row spread" ref={strip} tabIndex={-1} data-testid="away">
      <div role="status">
        <span className={'dot ' + link.kind} />
        <strong>{t('web.client.lastData', { time: date(at) })}</strong>
        <small>
          {link.kind === 'error'
            ? w(link.problem)
            : link.kind === 'pending'
              ? w(link.phone ? 'pendingPhone' : 'pending')
              : w('loading')}
          {link.kind === 'error' && (
            <>
              {' '}
              <code>
                {link.stage} / {link.problem}
              </code>
            </>
          )}
        </small>
      </div>
      {link.kind === 'error' && (
        <button
          className="primary"
          onClick={() => {
            // The button goes away as the link opens; focus stays with what it did.
            strip.current?.focus()
            void desk.select(host)
          }}
        >
          {w('reconnect')}
        </button>
      )}
      {unconfirmed && <small role="alert">{w('unknown')}</small>}
    </div>
  )
}

/** The sidebar row a screen was opened from. */
function rowOf(side: HTMLElement, from: Route): HTMLElement | undefined {
  const find = (selector: string, ok: (row: HTMLElement) => boolean = () => true) => [...side.querySelectorAll<HTMLElement>(selector)].find(ok)
  if (from.section === 'inbox') return find('[data-testid="sidebar-inbox"]')
  if (from.section === 'loops') return find('[data-loop-id]', (row) => row.dataset.loopId === from.id)
  if (from.section === 'bots') return find('[data-testid="sidebar-bot"]', (row) => row.dataset.sessionId === from.id)
  return from.createIn
    ? find('[data-testid="sidebar-add"]', (row) => row.closest<HTMLElement>('[data-workspace-id]')?.dataset.workspaceId === from.createIn)
    : find('[data-testid="sidebar-pane"]', (row) => row.dataset.sessionId === from.sessionId)
}
/** MC-515: Back returns focus to the row its screen came from, or to the search when that row is gone. A phone hid it meanwhile. */
function useRowFocus(route: Route, side: RefObject<HTMLElement | null>) {
  const from = useRef<Route>(undefined)
  const key = chosen(route)
  useLayoutEffect(() => {
    const last = from.current
    from.current = key ? route : undefined
    if (key || !last || !side.current) return
    const row = rowOf(side.current, last)
    if (row && !(row as HTMLButtonElement).disabled) row.focus()
    else side.current.querySelector<HTMLElement>('input[type="search"]')?.focus()
  }, [key])
}

function ReceiptList({ desk, view, go }: Pick<Screen, 'view' | 'desk' | 'go'>) {
  useEffect(() => {
    if (!view.receipts.some((item) => item.state === 'pending')) return
    const timer = setTimeout(() => void desk.reconcile(), 3000)
    return () => clearTimeout(timer)
  }, [desk, view.receipts])
  if (!view.receipts.length) return null
  return (
    <section className="stack receipts" aria-label={w('receipt')}>
      {view.receipts.map((item) => (
        <div key={item.actionId} className="row spread">
          <div role="status">
            {/* The action ID is the page's own; people tell receipts apart by what each one says (MC-515). */}
            <strong>{w('receipt')}</strong>
            <small>
              {w(item.state === 'pending' ? 'checking' : item.state === 'accepted' ? 'received' : item.state)}
            </small>
            {item.state === 'accepted' && <code>{item.runId ?? item.sessionId ?? item.id}</code>}
          </div>
          <div className="actions">
            {item.state === 'accepted' && item.sessionId && view.data.sessions.some((p) => p.id === item.sessionId) && (
              <button onClick={() => go({ section: 'workspaces', sessionId: item.sessionId })}>
                {w('openWindow')}
              </button>
            )}
            {(item.state === 'unknown' || item.state === 'pending') && (
              <button onClick={() => void desk.reconcile()}>{w('checkAgain')}</button>
            )}
            <button onClick={() => desk.dismiss(view, item.actionId)}>{w('dismiss')}</button>
          </div>
        </div>
      ))}
    </section>
  )
}
