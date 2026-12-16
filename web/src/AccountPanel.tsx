import { useEffect, useRef, useState } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import { loadAccount, register, signIn, signOut, type Account, type Preview, Unauthorized } from './account'
import { type Desk } from './desk'
import { date, w, type Word } from './i18n'
import { label, reason } from './protocol'

type Confirm = { title: Word; item: string; run: () => Promise<unknown>; exit?: boolean }

export function useAccount(desk: Desk, onClear: () => void) {
  const [account, setAccount] = useState<Account>()
  const [busy, setBusy] = useState(true)
  const [error, setError] = useState<ReturnType<typeof reason> | 'linkSlow'>()
  const [recovery, setRecovery] = useState('')
  const [candidate, setCandidate] = useState<{ host: Preview; code: string }>()
  const [linked, setLinked] = useState<{ serverId: string; until: number }>()
  const [confirm, setConfirm] = useState<Confirm>()
  const channel = useRef<BroadcastChannel | null>(null)
  const generation = useRef(0)

  function clear() {
    generation.current++
    setBusy(false)
    setAccount(undefined)
    setCandidate(undefined)
    setConfirm(undefined)
    setError(undefined)
    setRecovery('')
    setLinked(undefined)
    desk.disconnect()
    onClear()
  }
  async function run(task: () => Promise<void>, login = false) {
    const current = ++generation.current
    setBusy(true)
    setError(undefined)
    try {
      await task()
    } catch (error) {
      if (generation.current !== current) return
      if (error instanceof Unauthorized && !login) clear()
      const code = reason(error)
      setError(login && (code === 'failed' || code === 'signInAgain') ? 'passkeyError' : code)
    } finally {
      if (generation.current === current) setBusy(false)
    }
  }
  async function refresh(initial = false) {
    const current = generation.current
    try {
      const next = await loadAccount()
      if (current !== generation.current) return
      if (account && next.account !== account.account) clear()
      setAccount(next)
      if (next.computers.some((c) => c.serverId === linked?.serverId)) setLinked(undefined)
    } catch (error) {
      if (initial && error instanceof Unauthorized) return
      throw error
    }
  }
  useEffect(() => {
    void run(() => refresh(true))
    if (typeof BroadcastChannel !== 'undefined') {
      channel.current = new BroadcastChannel('mighty-account')
      channel.current.onmessage = clear
    }
    return () => {
      generation.current++
      channel.current?.close()
    }
  }, [desk])
  useEffect(() => {
    if (!linked || busy || !account || error || confirm || candidate) return
    let checking = false
    const timer = setInterval(() => {
      if (checking) return
      if (Date.now() >= linked.until) {
        setLinked(undefined)
        setError('linkSlow')
        return
      }
      checking = true
      void run(() => refresh()).finally(() => {
        checking = false
      })
    }, 3000)
    return () => clearInterval(timer)
  }, [linked, busy, account, error, confirm, candidate])

  function login(type: 'login' | 'register' | 'recover', code?: string) {
    void run(async () => {
      const current = generation.current
      const secret = type === 'login' ? await signIn() : await register(code)
      if (current !== generation.current) return
      channel.current?.postMessage('changed')
      if (secret) setRecovery(secret)
      await refresh()
    }, true)
  }

  function exit() {
    clear()
    channel.current?.postMessage('changed')
  }
  const logout = (
    <button
      onClick={() =>
        void run(async () => {
          await signOut()
          exit()
        })
      }
    >
      {w('signOut')}
    </button>
  )
  const panel = (
    <fieldset disabled={busy} className="stack account">
      {recovery ? (
        <>
          <h3>{w('saveCode')}</h3>
          <code className="secret">{recovery}</code>
          <button className="primary" onClick={() => setRecovery('')}>
            {w('saved')}
          </button>
        </>
      ) : !account ? (
        <>
          <button className="primary" onClick={() => login('login')}>
            <Icon name="shield" size={18} />
            {w('login')}
          </button>
          <button onClick={() => login('register')}>{w('signup')}</button>
          <details>
            <summary>{w('recover')}</summary>
            <form
              className="stack"
              autoComplete="off"
              onSubmit={(e) => {
                e.preventDefault()
                const value = String(new FormData(e.currentTarget).get('code'))
                e.currentTarget.reset()
                login('recover', value.trim())
              }}
            >
              <label>
                {w('recoverHelp')}
                <input type="password" required name="code" autoComplete="off" maxLength={32} minLength={32} />
              </label>
              <button type="submit">{w('recover')}</button>
            </form>
          </details>
          {error === 'signInAgain' && logout}
        </>
      ) : (
        <>
          <div className="row spread">
            <h3>
              {w('account')} · {account.account.slice(0, 8)}
            </h3>
            <button className="plain" onClick={() => void run(() => refresh())}>
              <Icon name="rotate-ccw" size={15} />
              {w('refresh')}
            </button>
          </div>
          {confirm ? (
            <div className="stack">
              <strong>
                {w(confirm.title)} · {confirm.item}
              </strong>
              <p>{w(confirm.title === 'deleteAccount' ? 'deleteHelp' : 'removeHelp')}</p>
              <div className="actions">
                <button
                  className="danger"
                  onClick={() =>
                    void run(async () => {
                      const current = generation.current
                      setConfirm(undefined)
                      await confirm.run()
                      if (current !== generation.current) return
                      if (confirm.exit) exit()
                      else await refresh()
                    })
                  }
                >
                  {w('confirm')}
                </button>
                <button onClick={() => setConfirm(undefined)}>{w('cancel')}</button>
              </div>
            </div>
          ) : (
            <>
              {candidate ? (
                <div className="stack">
                  <strong>{label({ ...candidate.host, lastSeen: 0 })}</strong>
                  <p>{w('match')}</p>
                  <code>{candidate.host.fingerprint}</code>
                  <div className="actions">
                    <button
                      className="primary"
                      onClick={() =>
                        void run(async () => {
                          const current = generation.current
                          setCandidate(undefined)
                          await account.confirm(candidate.code, candidate.host)
                          if (current === generation.current)
                            setLinked({ serverId: candidate.host.serverId, until: Date.now() + 30000 })
                        })
                      }
                    >
                      {w('confirmLink')}
                    </button>
                    <button onClick={() => setCandidate(undefined)}>{w('cancel')}</button>
                  </div>
                </div>
              ) : (
                <form
                  className="stack"
                  autoComplete="off"
                  onSubmit={(e) => {
                    e.preventDefault()
                    const code = String(new FormData(e.currentTarget).get('code')).trim().toUpperCase()
                    e.currentTarget.reset()
                    void run(async () => {
                      const current = generation.current
                      const host = await account.inspect(code)
                      if (current === generation.current) setCandidate({ host, code })
                    })
                  }}
                >
                  <label>
                    {w('code')}
                    <input
                      name="code"
                      required
                      autoComplete="off"
                      spellCheck={false}
                      type="password"
                      minLength={12}
                      maxLength={12}
                      pattern="[0-9A-Fa-f]{12}"
                    />
                  </label>
                  <button type="submit" className="primary">
                    {w('inspect')}
                  </button>
                </form>
              )}
              {linked && <small role="status">{w('linked')}</small>}
              <details>
                <summary>
                  {w('devices')} · {w('account')}
                </summary>
                <div className="stack">
                  {account.devices.map((d) => (
                    <div className="row spread" key={d.id}>
                      <span>
                        {d.name}
                        <small>{d.id === account.device ? w('thisDevice') : date(d.seen)}</small>
                      </span>
                      <button
                        onClick={() =>
                          setConfirm({
                            title: 'revoke',
                            item: d.name,
                            run: () => account.revoke(d.id),
                            exit: d.id === account.device,
                          })
                        }
                      >
                        {w('revoke')}
                      </button>
                    </div>
                  ))}
                  {account.computers.map((c) => (
                    <div className="row spread" key={c.serverId}>
                      <span>{label(c)}</span>
                      <button
                        onClick={() =>
                          setConfirm({ title: 'unlink', item: label(c), run: () => account.unlink(c.serverId) })
                        }
                      >
                        {w('unlink')}
                      </button>
                    </div>
                  ))}
                  <button
                    className="danger"
                    onClick={() =>
                      setConfirm({
                        title: 'deleteAccount',
                        item: account.account.slice(0, 8),
                        run: account.remove,
                        exit: true,
                      })
                    }
                  >
                    {w('deleteAccount')}
                  </button>
                </div>
              </details>
              {logout}
            </>
          )}
        </>
      )}
      {busy && <small role="status">{w('loading')}</small>}
      {error && (
        <small role="alert">
          {w(error)} <code>account / {error}</code>
        </small>
      )}
    </fieldset>
  )
  return { account: recovery ? undefined : account, panel, recovery }
}
