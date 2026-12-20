import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import { Conversation } from './Conversation'
import { date, w, t } from './i18n'
import { label, pathId, type State } from './protocol'
import { created } from './sessions'
import { Back, Empty, Status, useDraft, useTask, type Screen } from './ui'

type Workspace = State['workspaces'][number]
function NewWindow({ screen, workspace, back }: { screen: Screen; workspace: Workspace; back: () => void }) {
  const { view, desk, go } = screen
  const agents = view.info.agents
  const [choice, select] = useState(agents[0])
  const task = useTask()
  const path = '/m1/workspaces/' + pathId(workspace.id) + '/sessions'
  const draft = useDraft(screen, path)
  const allowed = view.info.access.execute
  return (
    <div className="editor">
      <div className="row">
        <Back onClick={back} />
        <h2>{w('newWindow')}</h2>
      </div>
      <form
        className="panel stack pad"
        onSubmit={(event) => {
          event.preventDefault()
          if (!allowed || !choice || !agents.includes(choice) || draft.waiting) return
          void task.run(async () => {
            let reply: unknown
            try {
              reply = await desk.command(view, path, { kind: 'claude', provider: choice })
            } catch (error) {
              draft.hold(error)
              throw error
            }
            const { sessionId } = created.parse(reply)
            await desk.refresh(false)
            if (task.live()) go({ section: 'workspaces', sessionId })
          })
        }}
      >
        <small>{label(view.host)}</small>
        <h2 className="row">
          <Icon name="folder" size={20} />
          {workspace.name}
        </h2>
        <p>{w('newHelp')}</p>
        {agents.length ? (
          <label>
            {w('agent')}
            <select
              required
              value={choice ?? ''}
              disabled={task.busy || !allowed}
              onChange={(e) => select(e.target.value)}
            >
              {agents.map((id) => (
                <option key={id} value={id}>
                  {id}
                </option>
              ))}
            </select>
          </label>
        ) : (
          <small>{w('noAgent')}</small>
        )}
        {!allowed && <small>{w('lockedHelp')}</small>}
        <div className="actions">
          <button
            className="primary"
            type="submit"
            disabled={task.busy || draft.waiting || !allowed || !choice || !agents.includes(choice)}
          >
            <Icon name="plus" />
            {w('newWindow')}
          </button>
          <button type="button" disabled={task.busy} onClick={back}>
            {w('cancel')}
          </button>
        </div>
        {task.notice}
        {draft.notice}
      </form>
    </div>
  )
}

export function Workspaces({ screen }: { screen: Screen }) {
  const [search, setSearch] = useState('')
  const { view, go, route } = screen
  const { workspaces, sessions } = view.data
  const { sessionId, createIn } = route.section === 'workspaces' ? route : {}
  const selected = sessionId === undefined ? undefined : sessions.find((s) => s.id === sessionId)
  const workspaceId = createIn ?? selected?.workspaceId
  const workspace = workspaceId === undefined ? undefined : workspaces.find((ws) => ws.id === workspaceId)
  const home = () => go({ section: 'workspaces' })
  const query = search.trim().toLocaleLowerCase()
  const orderedGroups = useMemo(() => {
    const rows: { ws: Workspace; panes: State['sessions'] }[] = workspaces.map((ws) => ({ ws, panes: [] }))
    const byWorkspace = new Map(rows.map(({ ws, panes }) => [ws.id, panes]))
    for (const pane of sessions) byWorkspace.get(pane.workspaceId)?.push(pane)
    for (const { panes } of rows) panes.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
    return rows
  }, [workspaces, sessions])
  const groups = query
    ? orderedGroups
        .map(({ ws, panes }) => ({
          ws,
          panes: panes.filter((p) => [ws.name, p.title, p.provider].join(' ').toLocaleLowerCase().includes(query)),
        }))
        .filter(({ ws, panes }) => panes.length || ws.name.toLocaleLowerCase().includes(query))
    : orderedGroups
  const active = !!(sessionId || createIn)
  const searchBox = useRef<HTMLInputElement>(null)
  const detail = useRef<HTMLDivElement>(null)
  const activeButton = useRef<HTMLButtonElement>(null)
  const returnTo = useRef<HTMLButtonElement | HTMLInputElement>(null)
  // The list is hidden on narrow screens. Move focus only on navigation, never on a host update.
  useLayoutEffect(() => {
    if (sessionId || createIn) {
      returnTo.current = activeButton.current ?? searchBox.current
      detail.current?.focus()
    } else if (returnTo.current) {
      const target = returnTo.current
      returnTo.current = null
      if (target.isConnected && !target.disabled) target.focus()
      else searchBox.current?.focus()
    }
  }, [sessionId, createIn])
  const title = createIn && workspace ? w('newWindow') : selected?.title || selected?.provider || w('gone')
  if (!workspaces.length && !selected)
    return (
      <Empty title={w('empty')} icon="folder-open">
        <p>{w('scope')}</p>
      </Empty>
    )
  return (
    <div className={'split' + (active ? ' active' : '')}>
      <aside className="listing stack">
        <h2>{t('sidebar.workspacesHeader')}</h2>
        <input
          ref={searchBox}
          value={search}
          type="search"
          aria-label={w('search')}
          placeholder={w('search')}
          onChange={(e) => setSearch(e.target.value)}
        />
        {!groups.length && <small>{w('noMatch')}</small>}
        {groups.map(({ ws, panes }) => (
          <section key={ws.id} className="group">
            <div className="row spread groupTitle">
              <h3 className="row">
                <Icon name="folder" size={17} />
                {ws.name}
              </h3>
              <button
                ref={createIn === ws.id ? activeButton : undefined}
                className="plain"
                disabled={!view.info.access.execute}
                aria-label={w('newWindow') + ' · ' + ws.name}
                title={ws.name + ' · ' + w('newWindow')}
                onClick={() => go({ section: 'workspaces', createIn: ws.id })}
              >
                <Icon name="plus" />
                {w('newWindow')}
              </button>
            </div>
            {panes.map((pane) => (
              <button
                ref={sessionId === pane.id ? activeButton : undefined}
                className="item plain window"
                key={pane.id}
                aria-pressed={pane.id === sessionId}
                onClick={() => go({ section: 'workspaces', sessionId: pane.id })}
              >
                <span className="itemLabel">
                  <strong>{pane.title || pane.provider}</strong>
                  <small>{pane.preview?.text || pane.provider}</small>
                  <span className="row spread">
                    <Status session={pane} />
                    <small>{date(pane.updatedAt)}</small>
                  </span>
                </span>
              </button>
            ))}
            {!panes.length && <small>{w('noWindows')}</small>}
          </section>
        ))}
        {!view.info.access.execute && <small>{w('lockedHelp')}</small>}
      </aside>
      <div
        className="detail"
        ref={detail}
        role={active ? 'region' : undefined}
        aria-label={active ? [workspace?.name, title].filter(Boolean).join(' · ') : undefined}
        tabIndex={active ? -1 : undefined}
      >
        {createIn && workspace ? (
          <NewWindow key={createIn} screen={screen} workspace={workspace} back={home} />
        ) : selected ? (
          <Conversation
            key={selected.id}
            screen={screen}
            session={selected}
            source={workspace?.name ?? w('windows')}
            back={home}
          />
        ) : active ? (
          <Empty icon="triangle-alert" title={w('gone')}>
            <Back onClick={home} />
          </Empty>
        ) : (
          <Empty icon="message-square" title={w('chooseWindow')}>
            <p>{label(view.host)}</p>
          </Empty>
        )}
      </div>
    </div>
  )
}
