import { useCallback, useEffect, useState, useRef } from 'react'
import { useAccount } from './AccountPanel'
import type { Account } from './account'
import { content } from './Dashboard'
import { Desk } from './desk'
import { Shell } from './Shell'
import { Failure, reason, type Computer, type Problem } from './protocol'
import type { Proof } from './relay'
import { t, w } from './i18n'

function Pair({ known, add }: { known: Computer[]; add: (host: Computer, proof: Proof) => void }) {
  const [invalid, setInvalid] = useState<Problem>()
  return (
    <details>
      <summary>{w('oneTime')}</summary>
      <form
        className="stack"
        autoComplete="off"
        onSubmit={(event) => {
          event.preventDefault()
          const form = event.currentTarget
          const values = new FormData(form)
          form.reset()
          // The relay and its ciphers load when first needed, not with the first page (MC-514).
          import('./relay').then(
            ({ parseInvitation }) => {
              try {
                const { host, proof } = parseInvitation(String(values.get('details')), String(values.get('name')), known)
                setInvalid(undefined)
                add(host, proof)
              } catch (error) {
                setInvalid(reason(error))
              }
            },
            () => setInvalid('offline'),
          )
        }}
      >
        <label>
          {w('browser')}
          <input name="name" required maxLength={64} defaultValue={w('web')} />
        </label>
        <label>
          {w('paste')}
          <input type="password" name="details" required maxLength={2048} autoComplete="off" spellCheck={false} />
        </label>
        {invalid && <p role="alert">{w(invalid)}</p>}
        <button type="submit" className="primary">
          {t('phone.pair.connect')}
        </button>
      </form>
    </details>
  )
}

export function App() {
  const current = useRef<Account | undefined>(undefined)
  const [hosts, setHosts] = useState<Computer[]>([])
  const [proofs] = useState(() => new Map<string, Proof>())
  const [desk] = useState(
    () =>
      new Desk(async (host, events, signal) => {
        const account = current.current
        const match = account?.computers.find((c) => c.serverId === host.serverId)
        if (match && match.publicKey !== host.publicKey) throw new Failure('keyChanged')
        const proof = proofs.get(host.serverId) ?? (await account?.proof(host))
        if (signal.aborted) throw new Failure('offline')
        if (!proof) throw new Failure('revoked')
        const { openTunnel } = await import('./relay')
        if (signal.aborted) throw new Failure('offline')
        return openTunnel({ host, events, signal, proof })
      }),
  )
  const { account, panel, recovery } = useAccount(desk, () => {
    proofs.clear()
    desk.forget()
    setHosts([])
  })
  current.current = account
  const forget = useCallback(
    (serverId: string) => {
      proofs.delete(serverId)
      setHosts((old) => old.filter((c) => c.serverId !== serverId))
    },
    [proofs],
  )
  // A slow request or approval keeps the link so Retry can use it. Only a refusal ends it.
  useEffect(
    () =>
      desk.subscribe(() => {
        const view = desk.snapshot()
        if (
          view.kind === 'error' &&
          proofs.has(view.host.serverId) &&
          ['invalid', 'denied', 'revoked', 'keyChanged'].includes(view.problem)
        )
          forget(view.host.serverId)
      }),
    [desk, proofs, forget],
  )
  const computers = [...hosts, ...(account?.computers ?? []).filter((host) => !proofs.has(host.serverId))]
  return (
    <Shell
      desk={desk}
      computers={computers}
      start={
        <>
          {panel}
          {!recovery && (
            <Pair
              known={[...hosts, ...(account?.computers ?? [])]}
              add={(host, proof) => {
                proofs.set(host.serverId, proof)
                setHosts((old) => [host, ...old.filter((c) => c.serverId !== host.serverId)])
                void desk.select(host)
              }}
            />
          )}
          {hosts.map((host) => (
            <button className="plain" key={host.serverId} onClick={() => forget(host.serverId)}>
              {w('forgetTemporary')} · {host.name} · {host.serverId.slice(0, 6)}
            </button>
          ))}
        </>
      }
      content={content}
    />
  )
}
