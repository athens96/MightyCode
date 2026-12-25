import { useState } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import { Conversation } from './Conversation'
import { w } from './i18n'
import { label, pathId, type State } from './protocol'
import { created } from './sessions'
import { Back, barred, chosen, Detail, Empty, useDraft, useTask, type Screen } from './ui'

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
            const reply = await draft.send(() => desk.command(view, path, { kind: 'claude', provider: choice }))
            if (reply === undefined) return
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
        {!allowed && <small>{barred(view)}</small>}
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

/** What the sidebar's workspaces tab chose: a window, or the form for a new one. */
export function Workspaces({ screen }: { screen: Screen }) {
  const { view, go, route } = screen
  const { workspaces, sessions } = view.data
  const { sessionId, createIn } = route.section === 'workspaces' ? route : {}
  const selected = sessionId === undefined ? undefined : sessions.find((s) => s.id === sessionId)
  const workspaceId = createIn ?? selected?.workspaceId
  const workspace = workspaceId === undefined ? undefined : workspaces.find((ws) => ws.id === workspaceId)
  const home = () => go({ section: 'workspaces' })
  const active = !!(sessionId || createIn)
  const title = createIn && workspace ? w('newWindow') : selected?.title || selected?.provider || w('gone')
  if (!workspaces.length && !selected)
    return (
      <Empty title={w('empty')} icon="folder-open">
        <p>{w('scope')}</p>
      </Empty>
    )
  return (
    <Detail of={chosen(route)} label={[workspace?.name, title].filter(Boolean).join(' · ')}>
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
    </Detail>
  )
}
