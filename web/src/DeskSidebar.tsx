// MC-524: the desktop's own sidebar (native/windows/web/src/shell/Sidebar.tsx) over what this browser sees, and what it chooses shown
// in the main area. What only the computer may do (work status, review, folders, settings, menus) is not offered.
import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react'
import type { Offers } from '../../native/windows/web/src/app/offers'
import type { PushMessage } from '../../native/windows/web/src/bridge/protocol'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import {
  closeLoopDetailEvent,
  openLoopCreateEvent,
  openLoopDetailEvent,
  type OpenLoopCreateDetail,
} from '../../native/windows/web/src/loops/events'
import { openBotHomeEvent } from '../../native/windows/web/src/shell/BotHome'
import { switchSidebarTab, type SidebarTab } from '../../native/windows/web/src/shell/botTab'
import { Sidebar } from '../../native/windows/web/src/shell/Sidebar'
import { stillBots, stillState } from './away'
import { useBotCalls, useBotClock } from './botCalls'
import { useBots } from './botData'
import { loopRecord, shellOf, snapshotOf } from './deskMap'
import type { Args } from './deskPage'
import { DeskBox, useDeskServices, useDeskStore } from './DeskScreen'
import { t, w } from './i18n'
import { inboxWork } from './inboxWork'
import { loopRights, useSteering } from './loopCalls'
import { useLoops } from './loopData'
import { choose, scheme, subscribe, theme } from './theme'
import { useHidden, type Screen } from './ui'

const none: ReadonlySet<string> = new Set()

export function DeskSidebar({ screen }: { screen: Screen }) {
  const { desk, view, route, go } = screen
  const { data, host, info } = view
  const away = view.kind === 'stored'
  const bots = useBots(screen)
  const loops = useLoops(screen)
  const colours = useSyncExternalStore(subscribe, scheme, scheme)
  const chosenTheme = useSyncExternalStore(subscribe, theme, theme)
  const [closed, setClosed] = useState(() => desk.closed.get(host.serverId) ?? none)
  const at = useRef(route)
  at.current = route
  const tab = useRef<SidebarTab>('workspaces')
  const paneId = route.section === 'workspaces' ? route.sessionId : route.section === 'bots' ? route.id : undefined
  const created = route.section === 'workspaces' ? route.createIn : undefined
  useBotClock(bots.data?.timeZone)
  const messages = useMemo((): PushMessage[] => {
    const workspaceId = created ?? data.sessions.find((item) => item.id === paneId)?.workspaceId
    return [
      { kind: 'snapshot', snapshot: snapshotOf(data, { paneId, workspaceId, theme: colours, bots: bots.supported }) },
      {
        kind: 'shell',
        shell: shellOf(away ? stillState(data) : data, away && bots.data ? stillBots(bots.data) : bots.data, closed, info.appVersion),
      },
      // The tab stands while the first read is on its way; a computer with loops switched off has none, as in its own window.
      { kind: 'loops', enabled: loops.supported && loops.data?.enabled !== false, loops: (loops.data?.loops ?? []).map(loopRecord) },
    ]
  }, [away, data, bots.data, bots.supported, loops.data, loops.supported, closed, paneId, created, colours, info.appVersion])
  const store = useDeskStore(messages)
  const rights = loopRights(screen, loops)
  const bot = useBotCalls({ screen, store, data: bots.data, updating: bots.updating })
  const loop = useSteering({ screen, store, loops: loops.data?.loops ?? [], allowed: rights.allowed, locked: !!rights.locked || !loops.data, told: true })

  function toggle(id: string) {
    const next = new Set(closed)
    if (!next.delete(id)) next.add(id)
    desk.closed.set(host.serverId, next)
    setClosed(next)
  }
  const answer = (method: string, args: Args) => {
    const id = String(args.id ?? args.workspaceId)
    switch (method) {
      case 'selectSession':
        // The 봇 tab opens a bot's own screen, whose button leads on to its conversation.
        return go(tab.current === 'bots' ? { section: 'bots', id } : { section: 'workspaces', sessionId: id })
      case 'selectWorkspace':
      case 'toggleDisclosure':
        return toggle(id)
      case 'addMenu':
        return go({ section: 'workspaces', createIn: id })
      case 'setTheme':
        return choose(args.theme === 'light' ? 'light' : 'dark')
      default:
        return method.startsWith('loop') ? loop.answer(method, args) : bot.answer(method, args)
    }
  }
  const services = useDeskServices(store, answer)
  const offers: Offers = {
    has: (method, id) => method === 'addMenu' || bot.offers.has(method, id) || loop.offers.has(method, id),
    off: (method, id) => (method === 'addMenu' ? !info.access.execute : (method.startsWith('loop') ? loop : bot).offers.off(method, id)),
  }

  // The desktop's screens ask for each other by events of the window.
  useEffect(() => {
    const events: [string, (event: Event) => void][] = [
      [openBotHomeEvent, (event) => go({ section: 'bots', id: (event as CustomEvent<string>).detail })],
      [openLoopDetailEvent, (event) => go({ section: 'loops', id: (event as CustomEvent<string>).detail })],
      [closeLoopDetailEvent, () => at.current.section === 'loops' && go({ section: 'loops' })],
      [
        openLoopCreateEvent,
        (event) => {
          const { workspaceId, goal } = (event as CustomEvent<OpenLoopCreateDetail>).detail
          const id = at.current.section === 'loops' ? at.current.id : undefined
          go({ section: 'loops', id, create: true, seed: { workspaceId, goal } })
        },
      ],
    ]
    for (const [name, listen] of events) window.addEventListener(name, listen)
    return () => {
      for (const [name, listen] of events) window.removeEventListener(name, listen)
    }
  }, [go])
  // A screen kept over a reconnect, or opened from the inbox, has its row in the tab shown.
  const { section } = route
  const enabled = section === 'loops' ? loops.supported : bots.supported
  // After the sidebar listens for it (an effect of its own).
  useEffect(() => {
    if ((section === 'loops' || section === 'bots') && enabled) switchSidebarTab(section)
  }, [section, enabled])
  // The rows say how long ago a pane last moved; nothing else reads a quiet computer.
  const hidden = useHidden()
  const clocked = data.sessions.some((item) => item.row)
  useEffect(() => {
    if (hidden || !clocked || away) return
    const timer = setInterval(() => void desk.refresh(false), 60_000)
    return () => clearInterval(timer)
  }, [desk, hidden, clocked, away])

  // MC-515: what waits on a person, seen from every screen.
  // A count from before may be answered by now, so without a link there is none (MC-546).
  const { summary, counts, text } = inboxWork(view, bots)
  const waiting = summary.requests
  const notice = summary.checking ? text.checking : counts
  const inbox = w('inbox') + (waiting ? ', ' + w('inboxCount', { count: String(waiting) }) : '')
  return (
    <>
      <DeskBox services={services} offers={offers}>
        <Sidebar
          selectedLoopId={(route.section === 'loops' && route.id) || null}
          entry={
            <button
              type="button"
              className={'sidebar-entry' + (section === 'inbox' ? ' selected' : '')}
              data-testid="sidebar-inbox"
              aria-current={section === 'inbox' ? 'page' : undefined}
              aria-label={inbox}
              aria-description={notice || undefined}
              title={notice ? w('inbox') + ' · ' + notice : inbox}
              onClick={() => go({ section: 'inbox' })}
            >
              <span className="sidebar-entry-tile review-tile" aria-hidden="true">
                <Icon name="bell" size={12} weight={2.6} />
              </span>
              <span className="sidebar-entry-title">
                {w('inbox')}
                {notice && <span className="inboxNote">{notice}</span>}
              </span>
              {waiting > 0 && (
                <span className="sidebar-review-count" aria-hidden="true">
                  {waiting}
                </span>
              )}
            </button>
          }
          notes={(shown) => {
            tab.current = shown
            const read = shown === 'bots' ? bots : shown === 'loops' ? loops : undefined
            return (
              <div className="sideNotes">
                {!away && !info.access.execute && !info.access.respond && <small>{w('viewOnly')}</small>}
                {shown === 'loops' && loops.data && rights.locked && <small>{rights.locked}</small>}
                {read?.absent && <small>{t('web.client.notStored')}</small>}
                {read?.error && (
                  <small role="alert">
                    {w(read.error)}{' '}
                    <button type="button" className="btn" onClick={read.retry}>
                      {w('tryAgain')}
                    </button>
                  </small>
                )}
                {bot.notice}
                {loop.notice}
              </div>
            )
          }}
          tools={
            <>
              <button
                type="button"
                className="icon-button sidebar-footer-button"
                aria-pressed={chosenTheme === 'system'}
                aria-label={w('theme') + ': ' + w('themeSystem')}
                title={w('theme') + ': ' + w('themeSystem')}
                onClick={() => choose('system')}
              >
                <Icon name="monitor" size={15} />
              </button>
              <button
                type="button"
                className="icon-button sidebar-footer-button"
                aria-label={w('refresh')}
                title={w('refresh')}
                disabled={away}
                onClick={() => void desk.refresh()}
              >
                <Icon name="rotate-ccw" size={15} />
              </button>
            </>
          }
        />
      </DeskBox>
      {bot.dialog}
      {loop.dialog}
    </>
  )
}
