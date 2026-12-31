// The desktop's calls about a loop, for the sidebar's row menu and the loop report alike.
import type { Offers } from '../../native/windows/web/src/app/offers'
import type { Store } from '../../native/windows/web/src/store/store'
import { openAddress, visible, type Args } from './deskPage'
import { useAsk, useDeskServices, useSend } from './DeskScreen'
import { t, w } from './i18n'
import { loop, type Loop, type LoopRead } from './loopData'
import { Failure, label, pathId } from './protocol'
import { barred, useNow, type Screen } from './ui'

const verbs = {
  loopPause: 'pause',
  loopResume: 'resume',
  loopStop: 'stop',
  loopAddNote: 'note',
  loopProposalAnswer: 'proposal',
  loopPointSave: 'point',
  loopPointDrop: 'point',
} as const
type Method = keyof typeof verbs
const isVerb = (method: string): method is Method => Object.hasOwn(verbs, method)
// MC-573, MC-578: what an older app takes no answer about.
const needs: Partial<Record<Method, string>> = {
  loopProposalAnswer: 'loopProposals',
  loopPointSave: 'loopImprove',
  loopPointDrop: 'loopImprove',
}
/** What one call says besides the loop it is about. */
function inputOf(method: Method, { text, proposalId, accept, auto, situation, action }: Args) {
  if (method === 'loopAddNote') return { text: String(text ?? '').trim() }
  if (method === 'loopProposalAnswer') return { proposalId, accept, auto }
  if (method === 'loopPointSave') return { save: true, situation: String(situation ?? '').trim(), action: String(action ?? '').trim() }
  return method === 'loopPointDrop' ? { save: false } : {}
}

/** Whether this browser may steer a loop now, and why it may start none. */
export function loopRights({ view }: Pick<Screen, 'view'>, read: LoopRead) {
  const allowed = read.control && view.info.access.execute && !read.updating
  const locked = !read.control
    ? w('loopReadonly')
    : !view.info.access.execute
      ? barred(view)
      : !view.info.agents.length
        ? w('noAgent')
        : !view.data.workspaces.length
          ? t('loop.ui.noWorkspaceToStart')
          : undefined
  return { allowed, locked }
}

export type Steer = { screen: Screen; store: Store; loops: readonly Loop[]; allowed: boolean; locked: boolean }
/** The desktop's calls about a loop, answered with this browser's commands. */
export function useSteering({ screen, store, loops, allowed, locked, told }: Steer & { told: boolean }) {
  const { desk, view, go } = screen
  const task = useSend(told)
  const now = useNow(view)
  const offers: Offers = {
    has: (method, id) =>
      // A loop that ended goes on only from the computer.
      method === 'loopResume'
        ? loops.some((row) => row.id === id && ['paused', 'running'].includes(row.state))
        : isVerb(method)
          ? !needs[method] || view.info.capabilities.includes(needs[method])
          : method === 'loopStart' || method === 'selectSession',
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
    return isVerb(method) ? control(method, String(args.id), args) : null
  }
  const services = useDeskServices(store, answer)
  const { ask, dialog } = useAsk(services, offers, label(view.host), task.busy)
  async function control(method: Method, id: string, args: Args) {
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
      const reply = loop.parse(await desk.command(now(), '/m1/loops/' + pathId(id) + '/' + verbs[method], inputOf(method, args)))
      if (reply.id !== id) throw new Failure('protocol')
      return 'received'
    })
    return null
  }
  return { services, offers, answer, dialog, notice: task.notice }
}
