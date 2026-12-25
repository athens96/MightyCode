import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { BotDecision, ReportCard } from './BotCards'
import { useBots, type Bot } from './botData'
import { Decision } from './Decision'
import { date, t, w } from './i18n'
import { loopReason, loopStatus, useLoops, type Loop } from './loopData'
import { pathId, type Session } from './protocol'
import { detail } from './sessions'
import {
  Back,
  Empty,
  Loading,
  needsYou,
  Status,
  Text,
  useDetailFocus,
  useRead,
  type Route,
  type Screen,
} from './ui'

type Result = { key: string; at: string; title: string; source: string; summary?: string; route: Route }
const pending = needsYou

export function Inbox({ screen }: { screen: Screen }) {
  const { view, route, go } = screen
  const bots = useBots(screen)
  const loops = useLoops(screen)
  const away = view.kind === 'stored'
  const { sessionId, requestId, approvalId, reportId } = route.section === 'inbox' ? route : {}
  const active = !!(sessionId || approvalId || reportId)
  const focus = useDetailFocus(sessionId ?? approvalId ?? reportId)
  // Opened from the sidebar, which a phone hides: focus comes along.
  const list = useRef<HTMLElement>(null)
  useLayoutEffect(() => {
    if (!active) list.current?.focus()
  }, [])
  const approvals = bots.data?.approvals ?? []
  const approval = approvals.find((item) => item.id === approvalId)
  const report = bots.data?.reports.find((item) => item.id === reportId)
  const waiting = view.data.sessions.filter(pending)
  const selected = view.data.sessions.find((s) => s.id === sessionId)
  const byBot = new Map(bots.data?.bots.map((item) => [item.id, item]))
  const byLoop = new Map(loops.data?.loops.map((item) => [item.paneId, item]))
  const workspace = (s: Session) => view.data.workspaces.find((item) => item.id === s.workspaceId)?.name
  function from(s: Session) {
    const bot = byBot.get(s.id)
    const run = byLoop.get(s.id)
    return (
      [workspace(s), bot ? '@' + bot.handle : undefined, run ? t('loop.ui.tab') + ' · ' + run.title : undefined]
        .filter(Boolean)
        .join(' · ') || s.provider
    )
  }
  const back = () => go({ section: 'inbox' })
  const results: Result[] = []
  for (const item of bots.data?.reports ?? []) {
    results.push({
      key: 'report/' + item.id,
      at: item.at,
      title: '@' + item.handle,
      source: item.job ?? w('report'),
      summary: item.summary,
      route: { section: 'inbox', reportId: item.id },
    })
  }
  for (const item of loops.data?.loops ?? []) {
    if (!['passed', 'failed', 'stopped'].includes(item.state)) continue
    results.push({
      key: 'loop/' + item.id,
      at: item.finishedAt ?? item.startedAt ?? '',
      title: item.title,
      source: t('loop.ui.tab') + ' · ' + loopStatus(item),
      summary: loopReason(item),
      route: { section: 'loops', id: item.id },
    })
  }
  for (const s of view.data.sessions) {
    if (pending(s) || s.waiting?.total || !['completed', 'error', 'stopped'].includes(s.status)) continue
    const bot = byBot.get(s.id)
    results.push({
      key: 'session/' + s.id,
      at: s.updatedAt,
      title: s.title || s.provider,
      source: from(s) + ' · ' + w(s.status),
      summary: s.preview?.text,
      route: bot ? { section: 'bots', id: s.id, chat: true } : { section: 'workspaces', sessionId: s.id },
    })
  }
  results.sort((a, b) => (Date.parse(b.at) || 0) - (Date.parse(a.at) || 0))
  const count = waiting.reduce((n, s) => n + pending(s), approvals.length)
  return (
    <div ref={focus.split} className={'split' + (active ? ' active' : '')}>
      <aside className="listing stack" ref={list} tabIndex={-1} aria-label={w('inbox')}>
        <div className="row">
          {!active && <Back className="phoneOnly" onClick={() => go({ section: 'workspaces' })} />}
          <h2>
            {w('inboxPending')}
            {!away && ' · ' + count}
          </h2>
        </div>
        {waiting.map((s) => (
          <button
            className="item window plain"
            key={'session/' + s.id}
            aria-current={s.id === sessionId ? 'true' : undefined}
            onClick={() => go({ section: 'inbox', sessionId: s.id })}
          >
            <span className="itemLabel">
              <strong>{s.title || s.provider}</strong>
              <small>{from(s)}</small>
              {s.hostOnly && <small>{w('hostOnly')}</small>}
              <Status session={s} />
            </span>
          </button>
        ))}
        {approvals.map((item) => (
          <button
            className="item window plain"
            aria-current={item.id === approvalId ? 'true' : undefined}
            key={'approval/' + item.id}
            onClick={() => go({ section: 'inbox', approvalId: item.id })}
          >
            <span className="itemLabel">
              <strong>
                @{item.handle} · {item.rule}
              </strong>
              <small>{item.title || item.subject}</small>
              <span className="badge waiting">{w('approveRun')}</span>
            </span>
          </button>
        ))}
        {bots.supported && !bots.data && <Loading {...bots} />}
        {loops.supported && !loops.data && <Loading {...loops} />}
        {/* MC-546: what waits for an answer is known only while connected: neither a count nor “nothing waits”. */}
        {away && <small>{t('web.client.awayInbox')}</small>}
        {!away && !count && (!bots.supported || bots.data) && <small>{w('noPending')}</small>}
        <h2>{w('results')}</h2>
        {results.slice(0, 40).map((row) => (
          <button
            className="item window plain"
            key={row.key}
            aria-current={row.route.section === 'inbox' && row.route.reportId === reportId ? 'true' : undefined}
            onClick={() => go(row.route)}
          >
            <span className="itemLabel">
              <strong>{row.title}</strong>
              <small>
                {row.source} · {date(row.at)}
              </small>
              {row.summary && <small>{row.summary}</small>}
            </span>
          </button>
        ))}
        {!results.length && <small>{w('noResults')}</small>}
      </aside>
      <div className="detail" {...focus.detail} aria-label={active ? w(reportId ? 'results' : 'asking') : undefined}>
        {!active ? (
          <Empty icon="bell" title={w('inboxPick')}>
            <p>{w('reviewPrompt')}</p>
          </Empty>
        ) : (
          <div className="editor">
            <div className="row">
              <Back onClick={back} />
              <h2>{reportId ? w('results') : w('asking')}</h2>
            </div>
            {selected ? (
              <Requests
                key={selected.id}
                screen={screen}
                session={selected}
                source={from(selected)}
                bot={byBot.get(selected.id)}
                run={byLoop.get(selected.id)}
                requestId={requestId}
              />
            ) : approval ? (
              <>
                <BotDecision
                  screen={screen}
                  pending={approval}
                  key={approval.id}
                  disabled={bots.updating}
                  paused={!!bots.data?.paused}
                />
                <button onClick={() => go({ section: 'bots', id: approval.paneId })}>{w('openBot')}</button>
              </>
            ) : report ? (
              <>
                <ReportCard screen={screen} report={report} key={report.id} />
                <button onClick={() => go({ section: 'bots', id: report.pane })}>{w('openBot')}</button>
              </>
            ) : !sessionId && bots.supported && !bots.data ? (
              <Loading {...bots} />
            ) : (
              <p role="status">{away ? t('web.client.awayInbox') : w('settled')}</p>
            )}
          </div>
        )}
      </div>
    </div>
  )
}

function Requests({
  screen,
  session,
  requestId,
  source,
  bot,
  run,
}: {
  screen: Screen
  session: Session
  source: string
  requestId?: string
  bot?: Bot
  run?: Loop
}) {
  const { go } = screen
  const path = pending(session) ? '/m1/sessions/' + pathId(session.id) : undefined
  const read = useRead(screen, path, session.revision, detail)
  const records = read.data?.session.id === session.id ? read.data : undefined
  const [selected, pick] = useState(requestId)
  // When the app clears a card, keep its identity. Never swap in another actionable request under the pointer.
  const only = records?.permissions.length === 1 ? records.permissions[0]?.id : undefined
  useEffect(() => {
    if (only && !selected) pick(only)
  }, [only, selected])
  const current = records?.permissions.find((p) => p.id === selected)
  return (
    <>
      <header className="stack">
        <div>
          <small>{source}</small>
          <h2>{session.title || session.provider}</h2>
        </div>
        <div className="actions">
          <button onClick={() => go({ section: 'workspaces', sessionId: session.id })}>{w('openWindow')}</button>
          {bot && <button onClick={() => go({ section: 'bots', id: bot.id })}>{w('openBot')}</button>}
          {run && <button onClick={() => go({ section: 'loops', id: run.id })}>{w('openLoop')}</button>}
        </div>
      </header>
      {(session.hostOnly || records?.hostOnly) && <p className="attention">{w('hostOnly')}</p>}
      {path && !records ? (
        <Loading error={read.data ? 'protocol' : read.error} retry={read.retry} absent={read.absent} />
      ) : (
        <>
          {records?.permissions.map(
            (p) =>
              p.id !== selected && (
                <button className="item" key={p.id} onClick={() => pick(p.id)}>
                  <span className="itemLabel">
                    <strong>{p.title}</strong>
                    <small>{p.summary}</small>
                  </span>
                </button>
              ),
          )}
          {current ? (
            <Decision
              screen={screen}
              pending={current}
              sessionId={session.id}
              key={JSON.stringify([current.runId, current.id])}
              disabled={read.updating}
            />
          ) : (
            (selected || !path || (!records?.permissions.length && !records?.hostOnly)) && (
              <p role="status">{screen.view.kind === 'stored' ? t('web.client.awayInbox') : w('settled')}</p>
            )
          )}
        </>
      )}
    </>
  )
}
