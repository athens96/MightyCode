import { useCallback, useEffect, useLayoutEffect, useMemo, useState, useSyncExternalStore, type ReactNode } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import logo from '../../native/windows/web/src/assets/app-icon.png'
import { date, t, w } from './i18n'
import { label, type Computer } from './protocol'
import { choose, subscribe, theme, themes, type Theme } from './theme'
import { ListFold, needsYou, type Route, type Screen } from './ui'
import { DevicePictures } from './DevicePictures'
import type { Connected, Desk } from './desk'
import { pageUpdates, startScreen } from './update'

declare const __WEB_BUILD__: string
declare const __WEB_VERSION__: string
// Language files load after this module. Read the titles when the connected view renders.
export const sections = {
  workspaces: { title: () => t('sidebar.workspacesHeader'), icon: 'folder' },
  bots: { title: () => t('phone.tabs.bots'), icon: 'bot' },
  loops: { title: () => t('loop.ui.tab'), icon: 'refresh-cw' },
  inbox: { title: () => w('inbox'), icon: 'bell' },
} as const
export type Section = keyof typeof sections
/** The page's name in the tab and history, after the screen's own (MC-515). */
const pageName = () => 'Mighty Code · ' + w('web')
interface Props {
  desk: Desk
  computers: Computer[]
  start: ReactNode
  content(screen: Screen): ReactNode
  /** The administrator's screen (MC-509), given only to an administrator's account. */
  manage?: (close: () => void) => ReactNode
  /** MC-513: this browser's device id when it reaches `host` with its account key, shown as pictures while it waits. */
  device?: (host: Computer) => string | undefined
}

export function Shell({ desk, computers, start, content, manage, device }: Props) {
  useEffect(desk.watch, [desk])
  const view = useSyncExternalStore(desk.subscribe, desk.snapshot)
  const [managing, setManaging] = useState(false)
  const admin = !!manage
  useEffect(() => {
    if (!admin) setManaging(false)
  }, [admin])
  const close = useCallback(() => setManaging(false), [])
  const host = view.kind === 'start' ? undefined : view.host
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
    else if (view.kind !== 'online') document.title = hostName ? hostName + ' · ' + pageName() : pageName()
  }, [managing, view.kind, hostName])
  return (
    <>
      <header className="top">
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
            <span className={'dot ' + view.kind} />
            {view.kind === 'online'
              ? t('settings.mobileRemote.connectedBadge')
              : view.kind === 'error'
                ? w('disconnected')
                : view.kind === 'pending'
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
      ) : view.kind === 'online' ? (
        <WorkspaceFrame key={view.epoch} view={view} desk={desk} content={content} />
      ) : (
        <main className="empty">
          <Icon name={view.kind === 'error' ? 'monitor-x' : 'hourglass'} size={35} />
          <h1>{label(view.host)}</h1>
          {/* The header's status already announces waiting and connecting; a problem is an alert here (MC-515). */}
          <p role={view.kind === 'error' ? 'alert' : undefined}>
            {view.kind === 'error' ? w(view.problem) : w(view.kind === 'pending' && view.phone ? 'pendingPhone' : view.kind)}
          </p>
          {view.kind === 'pending' && <DevicePictures device={device?.(view.host)} />}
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
            {view.kind === 'error' && ['offline', 'busy', 'timeout', 'slow', 'authOffline'].includes(view.problem) && (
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

function WorkspaceFrame({ view, desk, content }: Pick<Props, 'desk' | 'content'> & { view: Connected }) {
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
  const { section } = route
  // The menu and the list fold apart from each other; a folded menu keeps its icons (MC-504).
  const [menu, toggleMenu] = useFold(desk, 'menu')
  const [list, toggleList] = useFold(desk, 'list')
  const fold = useMemo(() => ({ folded: list, toggle: toggleList }), [list, toggleList])
  const menuName = w(menu ? 'expandMenu' : 'collapseMenu')
  // MC-515: what waits on a person, shown on the menu so it is seen from every screen.
  const waiting = view.data.sessions.reduce((sum, s) => sum + needsYou(s), 0)
  const hostName = label(view.host)
  useEffect(() => {
    document.title = [sections[section].title(), hostName, pageName()].join(' · ')
  }, [section, hostName])
  return (
    <main className={'frame' + (menu ? ' menu-folded' : '') + (list ? ' list-folded' : '')}>
      <nav aria-label={w('nav')}>
        <button
          className="plain iconBtn fold"
          aria-expanded={!menu}
          aria-label={menuName}
          title={menuName}
          onClick={toggleMenu}
        >
          <Icon name="panel-left" size={18} />
        </button>
        {Object.entries(sections).map(([key, item]) => {
          const count = key === 'inbox' ? waiting : 0
          const title = item.title()
          const name = count ? title + ', ' + w('inboxCount', { count: String(count) }) : title
          return (
            <button
              key={key}
              aria-current={key === section ? 'page' : undefined}
              aria-label={menu || count ? name : undefined}
              title={menu || count ? name : undefined}
              className="plain"
              onClick={() => {
                if (key === 'workspaces' || key === 'bots' || key === 'loops' || key === 'inbox') go({ section: key })
              }}
            >
              <Icon name={item.icon} size={18} />
              <span className="label">{title}</span>
              {count > 0 && (
                <span className="navCount" aria-hidden="true">
                  <span className="dot" />
                  {count}
                </span>
              )}
            </button>
          )
        })}
        <div className="spacer" />
        {!view.info.access.execute && !view.info.access.respond && <small>{w('viewOnly')}</small>}
        <ThemeButton />
        <button
          className="plain"
          onClick={() => void desk.refresh()}
          aria-label={w('refresh')}
          title={menu ? w('refresh') : undefined}
        >
          <Icon name="rotate-ccw" />
          <span className="label">{w('refresh')}</span>
        </button>
      </nav>
      <div className="page">
        <h1 className="sr-only">{sections[section].title() + ' · ' + hostName}</h1>
        <ReceiptList view={view} desk={desk} go={go} />
        <section key={section} className="screen">
          <ListFold.Provider value={fold}>{content({ view, desk, route, go })}</ListFold.Provider>
        </section>
      </div>
    </main>
  )
}

const themeIcon = { system: 'monitor', light: 'sun', dark: 'moon' } as const
const themeWord = { system: 'themeSystem', light: 'themeLight', dark: 'themeDark' } as const

/** MC-506: the page's colours, in turn the system's, light and dark. */
function ThemeButton() {
  const current = useSyncExternalStore(subscribe, theme, theme)
  const next: Theme = themes[(themes.indexOf(current) + 1) % themes.length]!
  const name = w('theme') + ': ' + w(themeWord[current])
  return (
    <button
      className="plain"
      onClick={() => choose(next)}
      aria-label={name}
      title={name + ' → ' + w(themeWord[next])}
    >
      <Icon name={themeIcon[current]} />
      <span className="label">{w(themeWord[current])}</span>
    </button>
  )
}

function useFold(desk: Desk, column: keyof Desk['folded']) {
  const [folded, show] = useState(() => desk.folded[column])
  const toggle = useCallback(() => {
    desk.folded[column] = !desk.folded[column]
    show(desk.folded[column])
  }, [desk, column])
  return [folded, toggle] as const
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
