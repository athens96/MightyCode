// A loop: the desktop's loop report (native/windows/web/src/loops); the list is the sidebar's. What only the computer may do (merge,
// discard, complete, delete, copy the report, open files) is not offered.
import { useMemo } from 'react'
import { summarizeWork, workText } from '../../mobile/src/api/my-work'
import type { PushMessage } from '../../native/windows/web/src/bridge/protocol'
import { LoopDetail } from '../../native/windows/web/src/loops/LoopDetail'
import type { LoopRecord } from '../../native/windows/web/src/loops/types'
import { loopRecord, loopRounds, snapshotOf } from './deskMap'
import { DeskDetail, useDeskStore } from './DeskScreen'
import { t, w } from './i18n'
import { loopRights, useSteering, type Steer } from './loopCalls'
import { LoopCreate } from './LoopCreate'
import { rounds, useLoops, type Loop } from './loopData'
import { pathId } from './protocol'
import { Back, Detail, Empty, Loading, useRead, type Screen } from './ui'

export function Loops({ screen }: { screen: Screen }) {
  const read = useLoops(screen)
  const { route, go, view } = screen
  const { id, create, seed } = route.section === 'loops' ? route : {}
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
  const { allowed, locked } = loopRights(screen, read)
  const steer = { screen, store, loops: loops ?? [], allowed, locked: !!locked }
  const { services } = useSteering({ ...steer, told: false })
  if (!read.supported) return <Empty icon="refresh-cw" title={w('unsupported')} />
  if (!read.data) return <Loading {...read} />
  if (!read.data.enabled) return <Empty icon="refresh-cw" title={t('phone.loops.disabled')} />
  const at = records.findIndex((row) => row.id === id)
  const record = records[at]
  const back = () => go({ section: 'loops' })
  return (
    <>
      <Detail of={id} label={record?.title || record?.goal}>
        {record ? (
          <Report key={record.id} {...steer} item={loops![at]!} record={record} back={back} updating={read.updating} />
        ) : (
          <Empty icon="refresh-cw" title={w(id ? 'gone' : 'loopPick')}>
            {id && <Back onClick={back} />}
          </Empty>
        )}
      </Detail>
      {/* A goal being written stays over a lost link (MC-546). */}
      {create && (!locked || view.kind === 'stored') && (
        <LoopCreate screen={screen} services={services} seed={seed ?? {}} close={() => go({ section: 'loops', id })} />
      )}
    </>
  )
}

type ReportProps = Steer & { item: Loop; record: LoopRecord; back: () => void; updating: boolean }
function Report({ item, record, back, updating, ...steer }: ReportProps) {
  const { screen } = steer
  const { view, go } = screen
  const read = useRead(screen, '/m1/loops/' + pathId(item.id) + '/rounds', view.data.loopsRevision, rounds)
  const turns = useMemo(() => (read.data ? loopRounds(read.data) : null), [read.data])
  const { services, offers, dialog, notice } = useSteering({ ...steer, told: false })
  const session = view.data.sessions.find((s) => s.id === item.paneId && s.workspaceId === item.workspaceId)
  const work = summarizeWork(session ? [session] : [], { connected: view.kind === 'online' && !updating, respond: view.info.access.respond })
  return (
    <>
      <DeskDetail
        back={back}
        services={services}
        offers={offers}
        bar={
          <>
            {work.computer > 0 && <small>{workText(t).computer(work.computer)}</small>}
            {session && work.requests > 0 && (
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
