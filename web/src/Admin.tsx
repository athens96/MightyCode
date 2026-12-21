import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import type { Action, Administer, Member, Overview, SignUp } from './account'
import { date, language, t, w, type Word } from './i18n'
import { reason } from './protocol'

const modes = { open: 'signupOpen', approval: 'signupApproval', closed: 'signupClosed' } as const
const standing = {
  active: ['statusActive', 'success'],
  pending: ['statusPending', 'waiting'],
  blocked: ['statusBlocked', 'error'],
} as const
// What the administrator can do to an account in each state; an administrator's own row offers nothing.
const actions: Record<Member['status'], [Action, Word, string?][]> = {
  pending: [
    ['approve', 'approve', 'primary'],
    ['block', 'block'],
  ],
  active: [
    ['signout', 'signOutEverywhere'],
    ['block', 'block'],
  ],
  blocked: [['unblock', 'unblock']],
}

const count = (value: number) => new Intl.NumberFormat(language).format(value)
const megabytes = (bytes: number) =>
  new Intl.NumberFormat(language, { style: 'unit', unit: 'megabyte', maximumFractionDigits: 1 }).format(bytes / 1e6)
const seconds = (time: number | null) => (time ? date(time * 1000) : '—')
const who = (m: Member) => m.email ?? m.name ?? m.id.slice(0, 8)

/** MC-509: the administrator's screen. The service's state, its accounts and who may sign up. */
export function Admin({ admin, close }: { admin: Administer; close: () => void }) {
  const [overview, setOverview] = useState<Overview>()
  const [members, setMembers] = useState<Member[]>([])
  const [busy, setBusy] = useState(true)
  const [error, setError] = useState<ReturnType<typeof reason>>()
  const [doomed, setDoomed] = useState<Member>()
  const alive = useRef(true)

  const run = useCallback(
    async (task?: () => Promise<unknown>) => {
      setBusy(true)
      setError(undefined)
      try {
        await task?.()
        const [next, list] = await Promise.all([admin.overview(), admin.accounts()])
        if (!alive.current) return
        setOverview(next)
        setMembers(list)
      } catch (failure) {
        if (alive.current) setError(reason(failure))
      } finally {
        if (alive.current) setBusy(false)
      }
    },
    [admin],
  )
  useEffect(() => {
    alive.current = true
    void run()
    return () => {
      alive.current = false
    }
  }, [run])

  return (
    <fieldset disabled={busy} className="manage stack">
      <div className="row spread">
        <h2>{w('manage')}</h2>
        <div className="actions">
          <button className="plain" onClick={() => void run()}>
            <Icon name="rotate-ccw" size={15} />
            {w('refresh')}
          </button>
          <button className="plain" onClick={close}>
            <Icon name="x" size={15} />
            {t('common.close')}
          </button>
        </div>
      </div>
      {busy && <small role="status">{w('loading')}</small>}
      {error && (
        <p role="alert">
          {w(error)} <code>admin / {error}</code>
        </p>
      )}
      {overview && (
        <section className="panel pad stack" aria-label={w('serviceStatus')}>
          <h3>{w('serviceStatus')}</h3>
          <dl className="stats">
            <Stat name="release" value={overview.release ?? '—'} />
            <Stat name="started" value={seconds(overview.started)} />
            <Stat name="runtime" value={overview.node} />
            <Stat name="database" value={megabytes(overview.dbBytes)} />
            <Stat name="backup" value={seconds(overview.backup.last)}>
              {w('backups', { count: count(overview.backup.count) })}
            </Stat>
            <Stat name="members" value={count(overview.accounts.total)}>
              {(['active', 'pending', 'blocked'] as const)
                .map((s) => w(standing[s][0]) + ' ' + count(overview.accounts[s]))
                .join(' · ')}
            </Stat>
            <Stat name="computers" value={count(overview.hosts)} />
            <Stat name="devices" value={count(overview.devices)} />
            <Stat name="sessions" value={count(overview.sessions)} />
            <Stat name="signIns" value={count(overview.events.signIn)} />
            <Stat name="deniedCalls" value={count(overview.events.denied)} />
            <Stat name="rateLimited" value={count(overview.events.rateLimit)} />
          </dl>
        </section>
      )}
      {overview && (
        <section className="panel pad stack" aria-label={w('signupMode')}>
          <h3>{w('signupMode')}</h3>
          <div className="segmented" role="group" aria-label={w('signupMode')}>
            {(Object.keys(modes) as SignUp[]).map((mode) => (
              <button
                key={mode}
                aria-pressed={overview.signup === mode}
                onClick={() => {
                  if (overview.signup !== mode) void run(() => admin.signup(mode))
                }}
              >
                {w(modes[mode])}
              </button>
            ))}
          </div>
          <small>{w('signupHelp')}</small>
        </section>
      )}
      {overview && (
        <section className="panel pad stack" aria-label={w('members')}>
          <h3>
            {w('members')} · {count(members.length)}
          </h3>
          {doomed && (
            <div className="notice stack">
              <strong>
                {w('deleteAccount')} · {who(doomed)}
              </strong>
              <p>{w('memberDeleteHelp')}</p>
              <div className="actions">
                <button
                  className="danger"
                  onClick={() => {
                    const id = doomed.id
                    setDoomed(undefined)
                    void run(() => admin.act(id, 'delete'))
                  }}
                >
                  {w('confirm')}
                </button>
                <button onClick={() => setDoomed(undefined)}>{w('cancel')}</button>
              </div>
            </div>
          )}
          <ul className="members">
            {members.map((m) => (
              <li key={m.id} className="member">
                <div className="grow">
                  <strong>{who(m)}</strong>
                  <small>
                    {[
                      m.email && m.name,
                      w('joined') + ' ' + seconds(m.created),
                      w('lastSeen') + ' ' + seconds(m.seen),
                      w('computers') + ' ' + count(m.hosts),
                      w('devices') + ' ' + count(m.devices),
                      w(m.google ? 'googleLinked' : 'passkeyOnly'),
                    ]
                      .filter(Boolean)
                      .join(' · ')}
                  </small>
                </div>
                <span className={'badge ' + standing[m.status][1]}>{w(standing[m.status][0])}</span>
                {m.admin ? (
                  <span className="chip">{w('administrator')}</span>
                ) : (
                  <div className="actions">
                    {actions[m.status].map(([action, word, look]) => (
                      <button key={action} className={look} onClick={() => void run(() => admin.act(m.id, action))}>
                        {w(word)}
                      </button>
                    ))}
                    <button className="danger" onClick={() => setDoomed(m)}>
                      {w('deleteAccount')}
                    </button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
    </fieldset>
  )
}

function Stat({ name, value, children }: { name: Word; value: string; children?: ReactNode }) {
  return (
    <div>
      <dt>{w(name)}</dt>
      <dd>
        {value}
        {children && <small>{children}</small>}
      </dd>
    </div>
  )
}
