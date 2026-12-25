import { useCallback, useEffect, useMemo, useState, useRef } from 'react'
import { useAccount } from './AccountPanel'
import { administer, type Account } from './account'
import { Admin } from './Admin'
import { content, sidebar } from './Dashboard'
import { Desk } from './desk'
import { Shell } from './Shell'
import { Failure, reason, type Computer, type Problem } from './protocol'
import type { Proof } from './relay'
import { Stock } from './shelf'
import { t, w } from './i18n'

function Pair({
  summary,
  known,
  add,
}: {
  summary: string
  known: () => Computer[]
  add: (host: Computer, proof: Proof) => void
}) {
  const [invalid, setInvalid] = useState<Problem>()
  return (
    <details>
      <summary>{summary}</summary>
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
                const { host, proof } = parseInvitation(String(values.get('details')), String(values.get('name')), known())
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
  const [stock] = useState(() => new Stock())
  const [desk] = useState(
    () =>
      new Desk(async (host, events, signal) => {
        const account = current.current
        const match = account?.computers.find((c) => c.serverId === host.serverId)
        if (match && match.publicKey !== host.publicKey) throw new Failure('keyChanged')
        const proof = proofs.get(host.serverId) ?? (await account?.proof(host))
        if (signal.aborted) throw new Failure('offline')
        if (!proof) throw new Failure('revoked')
        const { openTunnel } = await import('./relay').catch(() => {
          throw new Failure('offline')
        })
        if (signal.aborted) throw new Failure('offline')
        return openTunnel({ host, events, signal, proof })
      },
      // MC-546: only a computer of the signed-in account is stored. A one-time paste is temporary and never is.
      (host) => (current.current && !proofs.has(host.serverId) ? stock.shelf(current.current, host) : undefined)),
  )
  // The one-time paste: under the add-a-computer card when signed in, on its own otherwise (MC-510).
  const pair = (summary: string) => (
    <Pair
      summary={summary}
      known={() => [...hosts, ...(current.current?.computers ?? [])]}
      add={(host, proof) => {
        proofs.set(host.serverId, proof)
        setHosts((old) => [host, ...old.filter((c) => c.serverId !== host.serverId)])
        void desk.select(host)
      }}
    />
  )
  const { account, panel } = useAccount(
    desk,
    () => {
      proofs.clear()
      desk.forget()
      stock.forget()
      setHosts([])
    },
    pair,
    () => stock.nobody(),
  )
  current.current = account
  // What is stored follows the account: opened when its sign-in is confirmed, cut to the computers it has now, gone with it.
  useEffect(() => {
    if (account) void stock.use(account)
    else stock.forget()
    const view = desk.snapshot()
    const listed = (host: Computer) =>
      proofs.has(host.serverId) || account?.computers.some((c) => c.serverId === host.serverId && c.publicKey === host.publicKey)
    if (view.kind === 'stored' && !listed(view.host)) desk.disconnect()
  }, [account, stock, desk, proofs])
  const id = account?.admin ? account.account : undefined
  const admin = useMemo(() => id && administer(id), [id])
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
          {!account && pair(w('oneTime'))}
          {hosts.map((host) => (
            <button className="plain" key={host.serverId} onClick={() => forget(host.serverId)}>
              {w('forgetTemporary')} · {host.name} · {host.serverId.slice(0, 6)}
            </button>
          ))}
        </>
      }
      content={content}
      sidebar={sidebar}
      manage={admin ? (close) => <Admin admin={admin} close={close} /> : undefined}
    />
  )
}
