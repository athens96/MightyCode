// The loops: the desktop's 루프 tab and loop report (native/windows/web/src/loops) over this computer's loops. What only the
// computer may do (merge, discard, complete, delete, copy the report, open files) is not offered.
import { useEffect, useMemo, useState } from 'react'
import type { Offers } from '../../native/windows/web/src/app/offers'
import type { PushMessage } from '../../native/windows/web/src/bridge/protocol'
import {
  closeLoopDetailEvent,
  openLoopCreateEvent,
  openLoopDetailEvent,
  type OpenLoopCreateDetail,
} from '../../native/windows/web/src/loops/events'
import { LoopDetail } from '../../native/windows/web/src/loops/LoopDetail'
import { LoopTab } from '../../native/windows/web/src/loops/LoopTab'
import type { LoopRecord } from '../../native/windows/web/src/loops/types'
import type { Store } from '../../native/windows/web/src/store/store'
import { loopRecord, loopRounds, snapshotOf } from './deskMap'
import { openAddress, visible, type Args } from './deskPage'
import { DeskDetail, DeskList, useAsk, useDeskServices, useDeskStore, useSend } from './DeskScreen'
import { t, w } from './i18n'
import { LoopCreate, type Seed } from './LoopCreate'
import { loop, rounds, useLoops, type Loop } from './loopData'
import { Failure, label, pathId } from './protocol'
import { Back, Empty, Loading, useDetailFocus, useRead, type Screen } from './ui'

const verbs = { loopPause: 'pause', loopResume: 'resume', loopStop: 'stop', loopAddNote: 'note' } as const
const isVerb = (method: string): method is keyof typeof verbs => Object.hasOwn(verbs, method)

export function Loops({ screen }: { screen: Screen }) {
  const read = useLoops(screen)
  const { route, go, view } = screen
  const { id, create } = route.section === 'loops' ? route : {}
  const [seed, plant] = useState<Seed>({})
  const loops = read.data?.loops
  const records = useMemo(() => (loops ?? []).map(loopRecord), [loops])
  const messages = useMemo(
    (): PushMessage[] => [
      { kind: 'snapshot', snapshot: snapshotOf(view.data) },
      { kind: 'loops', enabled: true, loops: records },
    ],
    [view.data, records],
  )
  const store = useDeskStore(messages)
  const focus = useDetailFocus(read.data?.enabled ? id : undefined)
  // The desktop's screens ask for each other by events of the window.
  useEffect(() => {
    const open = (event: Event) => go({ section: 'loops', id: (event as CustomEvent<string>).detail })
    const close = () => go({ section: 'loops' })
    const start = (event: Event) => {
      const { workspaceId, goal } = (event as CustomEvent<OpenLoopCreateDetail>).detail
      plant({ workspaceId, goal })
      go({ section: 'loops', id, create: true })
    }
    const events: [string, (event: Event) => void][] = [
      [openLoopDetailEvent, open],
      [closeLoopDetailEvent, close],
      [openLoopCreateEvent, start],
    ]
    for (const [name, listen] of events) window.addEventListener(name, listen)
    return () => {
      for (const [name, listen] of events) window.removeEventListener(name, listen)
    }
  }, [go, id])
  const allowed = read.control && view.info.access.execute && !read.updating
  const locked = !read.control
    ? w('loopReadonly')
    : !view.info.access.execute
      ? w('lockedHelp')
      : !view.info.agents.length
        ? w('noAgent')
        : !view.data.workspaces.length
          ? t('loop.ui.noWorkspaceToStart')
          : undefined
  const steer = { screen, store, loops: loops ?? [], allowed, locked: !!locked }
  const list = useSteering({ ...steer, told: true })
  if (!read.supported) return <Empty icon="refresh-cw" title={w('unsupported')} />
  if (!read.data) return <Loading {...read} />
  if (!read.data.enabled) return <Empty icon="refresh-cw" title={t('phone.loops.disabled')} />
  const at = records.findIndex((row) => row.id === id)
  const record = records[at]
  const back = () => go({ section: 'loops' })
  return (
    <div ref={focus.split} className={'split' + (id ? ' active' : '')}>
      <DeskList
        services={list.services}
        offers={list.offers}
        title={t('loop.ui.tab')}
        notes={
          <>
            {locked && <small>{locked}</small>}
            {list.notice}
          </>
        }
      >
        {(search) => <LoopTab search={search} selectedLoopId={id ?? null} />}
      </DeskList>
      <div className="detail" {...focus.detail} aria-label={record?.title || record?.goal}>
        {record ? (
          <Detail key={record.id} {...steer} item={loops![at]!} record={record} back={back} />
        ) : (
          <Empty icon="refresh-cw" title={w(id ? 'gone' : 'loopPick')}>
            {id && <Back onClick={back} />}
          </Empty>
        )}
      </div>
      {list.dialog}
      {create && !locked && (
        <LoopCreate screen={screen} services={list.services} seed={seed} close={() => go({ section: 'loops', id })} />
      )}
    </div>
  )
}

type Steer = { screen: Screen; store: Store; loops: readonly Loop[]; allowed: boolean; locked: boolean }
/** The desktop's calls about a loop, answered with this browser's four commands. */
function useSteering({ screen, store, loops, allowed, locked, told }: Steer & { told: boolean }) {
  const { desk, view, go } = screen
  const task = useSend(told)
  const offers: Offers = {
    has: (method, id) =>
      // A loop that ended goes on only from the computer.
      method === 'loopResume'
        ? loops.some((row) => row.id === id && ['paused', 'running'].includes(row.state))
        : isVerb(method) || method === 'loopStart' || method === 'selectSession',
    off: (method, id) => {
      if (method === 'selectSession') return !view.data.sessions.some((item) => item.id === id)
      if (method === 'loopStart') return locked
      return !allowed || task.busy || (method === 'loopResume' && loops.find((row) => row.id === id)?.state !== 'paused')
    },
  }
  const answer = (method: string, args: Args) => {
    if (method === 'openUrl') return openAddress(args.url)
    if (method === 'selectSession') {
      const sessionId = String(args.id)
      if (!offers.off(method, sessionId)) go({ section: 'workspaces', sessionId })
      return null
    }
    return isVerb(method) ? control(method, String(args.id), args.text) : null
  }
  const services = useDeskServices(store, answer)
  const { ask, dialog } = useAsk(services, offers, label(view.host), task.busy)
  async function control(method: keyof typeof verbs, id: string, text: unknown) {
    const row = loops.find((item) => item.id === id)
    if (!row || offers.off(method, id)) return null
    if (
      method === 'loopStop' &&
      !(await ask({
        title: t('phone.loops.stopConfirmTitle'),
        body: t('phone.loops.stopConfirmBody', { title: visible(row.title) }),
        danger: true,
        method,
        id,
      }))
    )
      return null
    await task.send(async () => {
      const verb = verbs[method]
      const input = verb === 'note' ? { text: String(text ?? '').trim() } : {}
      const reply = loop.parse(await desk.command(view, '/m1/loops/' + pathId(id) + '/' + verb, input))
      if (reply.id !== id) throw new Failure('protocol')
      return 'received'
    })
    return null
  }
  return { services, offers, dialog, notice: task.notice }
}

function Detail({ item, record, back, ...steer }: Steer & { item: Loop; record: LoopRecord; back: () => void }) {
  const { screen } = steer
  const { view, go } = screen
  const read = useRead(screen, '/m1/loops/' + pathId(item.id) + '/rounds', view.data.loopsRevision, rounds)
  const turns = useMemo(() => (read.data ? loopRounds(read.data) : null), [read.data])
  const { services, offers, dialog, notice } = useSteering({ ...steer, told: false })
  const session = view.data.sessions.find((s) => s.id === item.paneId && s.workspaceId === item.workspaceId)
  const pending = session && session.pendingPermissions + session.pendingQuestions > 0
  return (
    <>
      <DeskDetail
        back={back}
        services={services}
        offers={offers}
        bar={
          <>
            {pending && (
              <button className="primary" onClick={() => go({ section: 'inbox', sessionId: session.id })}>
                {w('viewRequest')}
              </button>
            )}
            {read.error && (
              <>
                <small role="alert">{w(read.error)}</small>
                <button onClick={read.retry}>{w('tryAgain')}</button>
              </>
            )}
            {notice}
          </>
        }
      >
        <LoopDetail loop={record} initialRounds={turns} />
      </DeskDetail>
      {dialog}
    </>
  )
}
