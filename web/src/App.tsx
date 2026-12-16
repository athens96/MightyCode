import { useState, useRef } from 'react'
import { useAccount } from './AccountPanel'
import type { Account } from './account'
import { Desk } from './desk'
import { Shell, sections } from './Shell'
import { Failure, type Computer } from './protocol'
import { openTunnel, parseInvitation, type Proof } from './relay'
import { t, w } from './i18n'

function Pair({add}: {add:(host:Computer, proof:Proof)=>void}) {
  const [invalid,setInvalid] = useState(false)
  return <details>
    <summary>{w('oneTime')}</summary>
    <form className="stack" autoComplete="off" onSubmit={event=>{
      event.preventDefault()
      const form = event.currentTarget
      const values = new FormData(form)
      form.reset()
      try {
        const {host,proof} = parseInvitation(String(values.get('details')),String(values.get('name')))
        setInvalid(false)
        add(host,proof)
      } catch { setInvalid(true) }
    }}>
      <label>{w('browser')}<input name="name" required maxLength={64} defaultValue={w('web')} /></label>
      <label>{w('paste')}<input type="password" name="details" required maxLength={2048} autoComplete="off" spellCheck={false} /></label>
      {invalid && <p role="alert">{w('invalid')}</p>}
      <button type="submit" className="primary">{t('phone.pair.connect')}</button>
    </form>
  </details>
}

export function App() {
  const current=useRef<Account|undefined>(undefined)
  const [hosts,setHosts] = useState<Computer[]>([])
  const [proofs] = useState(()=>new Map<string, Proof>())
  const [desk] = useState(()=>new Desk(async(host,events,signal)=>{
    const proof = proofs.get(host.serverId) ?? await current.current?.proof(host)
    if(signal.aborted)throw new Failure('offline')
    if (!proof) throw new Failure('revoked')
    return openTunnel({host,events,signal,proof})
  }))
  const {account,panel,recovery}=useAccount(desk,()=>{proofs.clear(); setHosts([])})
  current.current=account
  const computers = [...hosts,...(account?.computers??[]).filter(host=>!proofs.has(host.serverId))]
  return <Shell desk={desk} computers={computers} start={<>
    {panel}
    {!recovery &&
    <Pair add={(host,proof)=>{
      proofs.set(host.serverId,proof)
      setHosts(old=>[host,...old.filter(c=>c.serverId !== host.serverId)])
      void desk.select(host)
    }}/>}
  </>} content={(view,section)=><section className="empty">
    <h2>{sections[section].title}</h2>
    {view.data.workspaces.map(ws=><p key={ws.id}>{ws.name}</p>)}
    {!view.data.workspaces.length && <><p>{w('empty')}</p><small>{w('scope')}</small></>}
  </section>}/>
}
