import { useState, useSyncExternalStore, type ReactNode } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import logo from '../../native/windows/web/src/assets/app-icon.png'
import { date, t, w } from './i18n'
import { label, type Computer } from './protocol'
import type { Connected, Desk } from './desk'

export const sections = {
  workspaces: { title: t('sidebar.workspacesHeader'), icon: 'folder' },
  bots: { title: t('phone.tabs.bots'), icon: 'bot' },
  loops: { title: t('loop.ui.tab'), icon: 'refresh-cw' },
  inbox: { title: w('inbox'), icon: 'bell' },
} as const
export type Section = keyof typeof sections
interface Props {
  desk: Desk
  computers: Computer[]
  start: ReactNode
  content(view: Connected, section: Section): ReactNode
}

export function Shell({ desk, computers, start, content }: Props) {
  const view = useSyncExternalStore(desk.subscribe, desk.snapshot)
  const host = view.kind === 'start' ? undefined : view.host
  const list = host && !computers.some(c => c.serverId === host.serverId) ? [...computers, host] : computers
  return <>
    <header className="top">
      <button className="brand plain" onClick={desk.disconnect}>
        <img src={logo} width="31" height="31" alt="" /> Mighty Code <small>{w('web')}</small>
      </button>
      {list.length > 0 && <div className="hosts">
        <Icon name="monitor" size={17}/>
        <select aria-label={w('choose')} value={host?.serverId ?? ''} onChange={e => {
          const computer = list.find(c => c.serverId === e.target.value)
          if (computer) void desk.select(computer)
          else desk.disconnect()
        }}>
          <option value="">{w('add')}</option>
          {list.map(c => <option key={c.serverId} value={c.serverId}>{label(c)}</option>)}
        </select>
      </div>}
      {host && <div className="status" role="status">
        <span className={'dot ' + view.kind}/>
        {view.kind === 'online' ? t('settings.mobileRemote.connectedBadge') :
          view.kind === 'error' ? w('disconnect') : view.kind === 'pending' ? w('pending') : w('loading')}
      </div>}
      {host && <button className="plain iconBtn" aria-label={w('disconnect')} title={w('disconnect')} onClick={desk.disconnect}><Icon name="x" size={18}/></button>}
    </header>
    {view.kind === 'start' ? <main className="welcome">
      <section className="intro">
        <span className="eyebrow"><Icon name="shield" size={16}/>{w('private')}</span>
        <h1>{w('first')}</h1><p>{w('intro')}</p>
        <ol><li>{w('setup')}</li><li>{w('approval')}</li></ol>
      </section>
      <section className="panel setup">
        {computers.length > 0 && <><h2>{w('choose')}</h2>
          {computers.map(c => <button className="item" key={c.serverId} onClick={() => void desk.select(c)}>
            <Icon name="monitor" size={21}/><span>{label(c)}<small>{w('lastSeen')} · {date(c.lastSeen)}</small></span>
            <Icon name="chevron-right"/>
          </button>)}
        </>}
        {start}
      </section>
    </main> : view.kind === 'online' ?
      <WorkspaceFrame key={view.epoch} view={view} desk={desk} content={content}/> :
      <main className="empty">
        <Icon name={view.kind === 'error' ? 'monitor-x' : 'hourglass'} size={35}/>
        <h2>{label(view.host)}</h2>
        <p role="status">{view.kind === 'error' ? w(view.problem) : w(view.kind)}</p>
        <small>{w('lastSeen')} · {date(view.host.lastSeen)}</small>
        <div className="actions">
          {view.kind === 'error' && ['offline','busy','timeout'].includes(view.problem) &&
            <button className="primary" onClick={() => void desk.select(view.host)}>{t('automation.history.retry')}</button>}
          <button onClick={desk.disconnect}>{t('phone.questionnaire.back')}</button>
        </div>
      </main>}
  </>
}

function WorkspaceFrame({view, desk, content}: Pick<Props,'desk'|'content'> & {view: Connected}) {
  const [section, setSection] = useState<Section>('workspaces')
  return <main className="frame">
    <nav aria-label={w('nav')}>
      {Object.entries(sections).map(([key, item]) =>
        <button key={key} aria-current={key === section ? 'page' : undefined} className="plain"
          onClick={() => { if (key === 'workspaces' || key === 'bots' || key === 'loops' || key === 'inbox') setSection(key) }}>
          <Icon name={item.icon} size={18}/>{item.title}
        </button>)}
      <div className="spacer"/>
      {!view.info.access.execute && !view.info.access.respond && <small>{w('viewOnly')}</small>}
      <button className="plain" onClick={() => void desk.refresh()} aria-label={w('refresh')}><Icon name="rotate-ccw"/>{w('refresh')}</button>
    </nav>
    <section key={section} className="page">{content(view, section)}</section>
  </main>
}
