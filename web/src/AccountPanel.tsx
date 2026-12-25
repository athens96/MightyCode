import { Fragment, useEffect, useRef, useState, type ReactNode } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import {
  google,
  loadAccount,
  signIn,
  signOut,
  takeAddComputer,
  takeSignInResult,
  type Account,
  type Preview,
  type SignInResult,
  type Standing,
  Unauthorized,
} from './account'
import type { Desk, View } from './desk'
import { CodeForm, Countdown, useNearby } from './AddComputer'
import { date, t, w, type Word } from './i18n'
import { label, reason } from './protocol'
import { useConfirm, useFocusReturn } from './ui'

type Confirm = { key: string; title: Word; item: string; run: () => Promise<unknown>; exit?: boolean }
type Link = { serverId: string; until: number; start: View }
// What the page says when Google sends the browser back without a usable sign-in (MC-509).
const signInWords = {
  closed: 'signinClosed',
  blocked: 'signinBlocked',
  taken: 'signinTaken',
  cancelled: 'signinCancelled',
  failed: 'signinFailed',
} as const satisfies Record<Exclude<SignInResult, 'ok' | 'pending'>, Word>

/**
 * The account panel. `other` draws the one-time paste form under a given title, inside the add-a-computer card
 * for a signed-in account (MC-510). `onNobody`: the account server says no active account is signed in here (MC-546).
 */
export function useAccount(
  desk: Desk,
  onClear: () => void,
  other: (summary: string) => ReactNode = () => null,
  onNobody: () => void = () => {},
) {
  const [account, setAccount] = useState<Account | Standing>()
  const [busy, setBusy] = useState(true)
  const [error, setError] = useState<ReturnType<typeof reason> | 'linkSlow'>()
  const [result, setResult] = useState<SignInResult>()
  const [candidate, setCandidate] = useState<{ host: Preview; code: string }>()
  const [linked, setLinked] = useState<Link>()
  // MC-515: the panel is disabled while busy, so focus goes back to the pressed button after, or to the list's summary.
  const summary = useRef<HTMLElement>(null)
  const ask = useConfirm<Confirm>(!busy, () => summary.current)
  const confirm = ask.pending
  const back = useFocusReturn(!busy)
  // Focus follows the card to what it asks next: the computer found, then the wait for the computer.
  const candidateBox = useRef<HTMLDivElement>(null)
  const allowBox = useRef<HTMLDivElement>(null)
  // Shell can leave the start screen while this hook and the open-card preference stay alive.
  const [cardBox, setCardBox] = useState<HTMLElement | null>(null)
  // The app opened this page to add itself: bring the card into view once it shows (MC-515).
  const reveal = useRef(false)
  // A nearby computer whose request ran out while it was shown (MC-515).
  const [expired, setExpired] = useState(false)
  const shown = useRef(new Map<string, number>())
  // The add-a-computer card: open or closed by the person, or else open while the account has no computer (MC-510).
  const [adding, setAdding] = useState<boolean>()
  // A computer just linked from this page, to open once the profile lists it, so the app asks to allow this browser.
  const [select, setSelect] = useState<Link>()
  const channel = useRef<BroadcastChannel | null>(null)
  const generation = useRef(0)

  function clear() {
    generation.current++
    setBusy(false)
    setAccount(undefined)
    setCandidate(undefined)
    ask.close()
    setError(undefined)
    setResult(undefined)
    setLinked(undefined)
    setAdding(undefined)
    setSelect(undefined)
    desk.disconnect()
    onClear()
  }
  async function run(task: () => Promise<void>, login = false) {
    const current = ++generation.current
    back()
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
  function link(request: () => Promise<Preview>) {
    void run(async () => {
      const current = generation.current
      const start = desk.snapshot()
      const host = await request()
      if (current === generation.current) setLinked({ serverId: host.serverId, until: Date.now() + 30000, start })
    })
  }
  async function refresh(initial = false) {
    const current = generation.current
    try {
      const next = await loadAccount()
      if (current !== generation.current) return
      if (account && next.account !== account.account) clear()
      if (next.status !== 'active') onNobody()
      setAccount(next)
      if (linked && next.status === 'active' && next.computers.some((c) => c.serverId === linked.serverId)) {
        setLinked(undefined)
        setAdding(undefined)
        setSelect(linked)
      }
    } catch (error) {
      if (initial && error instanceof Unauthorized) return onNobody()
      throw error
    }
  }
  useEffect(() => {
    // Read before the profile loads, so the address bar and history lose `#signin=…` at once.
    const back = takeSignInResult()
    if (back) setResult(back)
    // The app opened this page to add itself (MC-510).
    if (takeAddComputer()) {
      setAdding(true)
      reveal.current = true
    }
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
    if (!linked || busy || account?.status !== 'active' || error || confirm || candidate) return
    let checking = false
    const timer = setInterval(() => {
      if (checking) return
      if (Date.now() >= linked.until) {
        setLinked(undefined)
        setError('linkSlow')
        return
      }
      checking = true
      // In the background: no busy panel, no loading line, focus stays where it is (MC-515).
      void refresh()
        .catch((failure: unknown) => {
          if (failure instanceof Unauthorized) clear()
        })
        .finally(() => {
          checking = false
        })
    }, 3000)
    return () => clearInterval(timer)
  }, [linked, busy, account, error, confirm, candidate])

  // Open the computer that was just linked: the app then shows its dialog to allow this browser.
  useEffect(() => {
    if (!select || account?.status !== 'active') return
    setSelect(undefined)
    // A later choice wins, even if the person has since returned to the start screen.
    if (desk.snapshot() !== select.start) return
    const host = account.computers.find((c) => c.serverId === select.serverId)
    if (host) void desk.select(host)
  }, [select, account, desk])
  const active = account?.status === 'active' ? account : undefined
  const open = !!active && (!!linked || !!candidate || (adding ?? active.computers.length === 0))
  const near = useNearby(active, !!cardBox && open && !linked && !confirm, (failure) => {
    if (failure instanceof Unauthorized) clear()
  })
  const now = Date.now() / 1000 + near.skew
  const found = linked ? [] : near.list.filter((c) => c.expires > now)
  const step = linked ? 3 : candidate || found.length > 0 ? 2 : 1
  const shownKey = found.map((c) => c.ticket).join(' ')
  useEffect(() => {
    // A request that left the list after its time ran out, not one this page added.
    const gone = [...shown.current].some(([ticket, expires]) => !found.some((c) => c.ticket === ticket) && expires <= now + 1)
    const fresh = found.some((c) => !shown.current.has(c.ticket))
    shown.current = new Map(found.map((c) => [c.ticket, c.expires]))
    if (linked || candidate || fresh) setExpired(false)
    if (gone && !linked && !candidate) setExpired(true)
  }, [shownKey, !!linked, !!candidate])
  useEffect(() => {
    if (candidate) candidateBox.current?.focus()
  }, [candidate])
  useEffect(() => {
    if (linked) allowBox.current?.focus()
  }, [!!linked])
  useEffect(() => {
    if (!cardBox || !reveal.current) return
    reveal.current = false
    cardBox.scrollIntoView?.({ block: 'start' })
    cardBox.focus({ preventScroll: true })
  }, [cardBox])

  // The passkey is only for accounts made before Google sign-in (MC-509).
  function login() {
    setResult(undefined)
    void run(async () => {
      const current = generation.current
      await signIn()
      if (current !== generation.current) return
      channel.current?.postMessage('changed')
      await refresh()
    }, true)
  }
  const toGoogle = (account?: string) =>
    void run(async () => {
      setResult(undefined)
      await google(account)
    })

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
  // MC-515: asked under the row it is about; Cancel takes focus, Escape closes, focus returns to the button that asked.
  const confirmation = (asked: Confirm) => (
    <div
      className="notice stack"
      role="group"
      aria-label={w(asked.title) + ' · ' + asked.item}
      onKeyDown={ask.onKeyDown}
    >
      <strong>
        {w(asked.title)} · {asked.item}
      </strong>
      <p>{w(asked.title === 'deleteAccount' ? 'deleteHelp' : 'removeHelp')}</p>
      <div className="actions">
        <button
          className="danger"
          onClick={() =>
            void run(async () => {
              const current = generation.current
              ask.close()
              await asked.run()
              if (current !== generation.current) return
              if (asked.exit) exit()
              else await refresh()
            })
          }
        >
          {w('confirm')}
        </button>
        <button autoFocus onClick={ask.close}>
          {w('cancel')}
        </button>
      </div>
    </div>
  )
  const errorView = error && (
    <small role="alert">
      {w(error)} <code>account / {error}</code>
    </small>
  )
  const stepClass = (n: number) => 'step ' + (n < step ? 'done' : n === step ? 'now' : 'later')
  const card = active && (
    <section ref={setCardBox} tabIndex={-1} className="addCard stack" aria-labelledby="add-computer-title">
      <div className="row spread">
        <h3 id="add-computer-title">{w('addComputer')}</h3>
        <span className="row">
          <span className="chip">{step} / 3</span>
          {!linked && active.computers.length > 0 && (
            <button
              type="button"
              className="plain iconBtn"
              aria-label={t('common.close')}
              title={t('common.close')}
              onClick={() => {
                setCandidate(undefined)
                setAdding(false)
              }}
            >
              <Icon name="x" size={16} />
            </button>
          )}
        </span>
      </div>
      <ol className="steps">
        <li className={stepClass(1)}>
          <span className="n" aria-hidden="true">
            {step > 1 ? '✓' : '1'}
          </span>
          <div className="stack">
            <strong>{w('stepStart')}</strong>
            {step === 1 && (
              <>
                <small>{w('stepStartHelp', { button: w('appButton') })}</small>
                <span className="row pendingLine">
                  <span className="dot running" />
                  <small>{w('waitingRequest')}</small>
                </span>
              </>
            )}
          </div>
        </li>
        <li className={stepClass(2)}>
          <span className="n" aria-hidden="true">
            {step > 2 ? '✓' : '2'}
          </span>
          <div className="stack">
            <strong>{w('stepAdd')}</strong>
            {candidate ? (
              <div className="stack candidate" ref={candidateBox} tabIndex={-1} aria-label={w('stepAdd')}>
                <strong>{label({ ...candidate.host, lastSeen: 0 })}</strong>
                <small>{w('match')}</small>
                <small>{w('codeLife')}</small>
                <code className="fingerprint">{candidate.host.fingerprint}</code>
                <div className="actions">
                  <button
                    className="primary"
                    onClick={() =>
                      link(async () => {
                        setCandidate(undefined)
                        await active.confirm(candidate.code, candidate.host)
                        return candidate.host
                      })
                    }
                  >
                    {w('confirmLink')}
                  </button>
                  <button onClick={() => setCandidate(undefined)}>{w('cancel')}</button>
                </div>
              </div>
            ) : (
              found.length > 0 && (
                <>
                  <small>{w('addCheck')}</small>
                  <ul className="nearby">
                    {found.map((c) => (
                      <li key={c.ticket} className="stack">
                        <span className="row spread">
                          <strong>{c.name}</strong>
                          <small>{c.platform === 'darwin' ? 'Mac' : 'Windows'}</small>
                        </span>
                        <code className="fingerprint">{c.fingerprint}</code>
                        <span className="row spread">
                          <Countdown expires={c.expires} skew={near.skew} />
                          <button
                            className="primary"
                            aria-label={w('addThis') + ' · ' + c.name}
                            onClick={() => link(() => active.claim(c.ticket, c.fingerprint))}
                          >
                            {w('addThis')}
                          </button>
                        </span>
                      </li>
                    ))}
                  </ul>
                </>
              )
            )}
          </div>
        </li>
        <li className={stepClass(3)}>
          <span className="n" aria-hidden="true">
            3
          </span>
          <div className="stack">
            <strong>{w('stepAllow')}</strong>
            {linked && (
              <div className="stack" ref={allowBox} tabIndex={-1}>
                <span className="row pendingLine" role="status">
                  <span className="dot running" />
                  {w('allowWait')}
                </span>
                <small>{w('linked')}</small>
              </div>
            )}
          </div>
        </li>
      </ol>
      {expired && <small role="status">{w('nearbyExpired')}</small>}
      {!linked && !candidate && (
        <details className="codeWay">
          <summary>{w('codeWay')}</summary>
          <CodeForm
            submit={(code) =>
              void run(async () => {
                const current = generation.current
                const host = await active.inspect(code)
                if (current === generation.current) setCandidate({ host, code })
              })
            }
          />
        </details>
      )}
      {errorView}
      {other(w('otherWays') + ' · ' + w('oneTime'))}
    </section>
  )
  const panel = (
    <fieldset disabled={busy} className="stack account">
      {result && result !== 'ok' && result !== 'pending' && (
        <p role={result === 'cancelled' ? 'status' : 'alert'}>{w(signInWords[result])}</p>
      )}
      {!account ? (
        <>
          <button className="primary" onClick={() => toGoogle()}>
            <Icon name="globe" size={18} />
            {w('googleLogin')}
          </button>
          {/* Closed sign-up takes no new accounts, so the page does not invite one (MC-515). */}
          <small>{w(result === 'closed' ? 'googleHelpClosed' : 'googleHelp')}</small>
          <button className="plain quiet" onClick={login}>
            <Icon name="shield" size={15} />
            {w('login')}
          </button>
          {error === 'signInAgain' && logout}
        </>
      ) : account.status !== 'active' ? (
        <div className="stack standing">
          <span className={'badge ' + (account.status === 'pending' ? 'waiting' : 'error')}>
            {w(account.status === 'pending' ? 'statusPending' : 'statusBlocked')}
          </span>
          <h3>{w('signedInAs', { email: account.email ?? account.name ?? account.account.slice(0, 8) })}</h3>
          <p>{w(account.status === 'pending' ? 'pendingHelp' : 'signinBlocked')}</p>
          <div className="actions">
            {account.status === 'pending' && (
              <button onClick={() => void run(() => refresh())}>
                <Icon name="rotate-ccw" size={15} />
                {w('refresh')}
              </button>
            )}
            {logout}
          </div>
        </div>
      ) : (
        <>
          <div className="row spread">
            <h3>{account.email ?? w('account') + ' · ' + account.account.slice(0, 8)}</h3>
            <button className="plain" onClick={() => void run(() => refresh())}>
              <Icon name="rotate-ccw" size={15} />
              {w('refresh')}
            </button>
          </div>
          {!account.google && !confirm && (
            <div className="notice stack">
              <strong className="row">
                <span className="dot" />
                {w('connectGoogle')}
              </strong>
              <small>{w('connectGoogleHelp')}</small>
              <button onClick={() => toGoogle(account.account)}>
                <Icon name="globe" size={16} />
                {w('connectGoogle')}
              </button>
            </div>
          )}
          {!confirm &&
            (open ? (
              card
            ) : (
              <button onClick={() => setAdding(true)}>
                <Icon name="plus" size={16} />
                {w('addComputer')}
              </button>
            ))}
          <details>
            <summary ref={summary}>{w('devicesAndAccount')}</summary>
            <div className="stack">
              {account.devices.map((d) => (
                <Fragment key={d.id}>
                  <div className="row spread">
                    <span>
                      {d.name}
                      <small>{d.id === account.device ? w('thisDevice') : date(d.seen)}</small>
                    </span>
                    <button
                      onClick={(e) =>
                        ask.open(
                          {
                            key: 'device ' + d.id,
                            title: 'revoke',
                            item: d.name,
                            run: () => account.revoke(d.id),
                            exit: d.id === account.device,
                          },
                          e.currentTarget,
                        )
                      }
                    >
                      {w('revoke')}
                    </button>
                  </div>
                  {confirm?.key === 'device ' + d.id && confirmation(confirm)}
                </Fragment>
              ))}
              {account.computers.map((c) => (
                <Fragment key={c.serverId}>
                  <div className="row spread">
                    <span>{label(c)}</span>
                    <button
                      onClick={(e) =>
                        ask.open(
                          {
                            key: 'computer ' + c.serverId,
                            title: 'unlink',
                            item: label(c),
                            run: () => account.unlink(c.serverId),
                          },
                          e.currentTarget,
                        )
                      }
                    >
                      {w('unlink')}
                    </button>
                  </div>
                  {confirm?.key === 'computer ' + c.serverId && confirmation(confirm)}
                </Fragment>
              ))}
              <button
                className="danger"
                onClick={(e) =>
                  ask.open(
                    {
                      key: 'account',
                      title: 'deleteAccount',
                      item: account.email ?? account.account.slice(0, 8),
                      run: account.remove,
                      exit: true,
                    },
                    e.currentTarget,
                  )
                }
              >
                {w('deleteAccount')}
              </button>
              {confirm?.key === 'account' && confirmation(confirm)}
            </div>
          </details>
          {!confirm && logout}
        </>
      )}
      {busy && <small role="status">{w('accountBusy')}</small>}
      {(!open || confirm) && errorView}
    </fieldset>
  )
  return { account: account?.status === 'active' ? account : undefined, panel }
}
