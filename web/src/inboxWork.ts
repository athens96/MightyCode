import { summarizeWork, workText } from '../../mobile/src/api/my-work'
import type { BotRead } from './botData'
import type { Shown } from './desk'
import { t } from './i18n'
import type { Detail, Permission } from './sessions'

/** Questions and plans have their own reply controls, independent of "allow once". */
export const answerable = (card: Permission) => !!(card.questionnaire || card.plan || card.canAllow)

/** A live detail has the actual cards, even from older computers that sent totals only. */
export function detailWork(data: Detail, respond: boolean) {
  const questions = data.permissions.filter((card) => card.questionnaire).length
  const available = data.permissions.filter(answerable)
  const work = summarizeWork([{
    id: data.session.id,
    pendingQuestions: questions,
    pendingPermissions: data.permissions.length - questions,
    computerPermissions: data.permissions.length - available.length,
    hostOnly: data.hostOnly || data.session.hostOnly,
  }], { respond })
  return { work, first: respond ? available[0] : undefined }
}

/** The inbox and its sidebar entry must refer to the same computer and the same rights.
 *  A bot's needsYou state can describe an existing pane. Only its separate run approvals count here. */
export function inboxWork(view: Shown, bots: BotRead) {
  const connected = view.kind === 'online'
  const respond = view.info.access.respond
  const summary = summarizeWork(view.data.sessions, { connected, respond })
  const approvals = connected && !bots.updating
    ? [...new Map(bots.data?.approvals.map((item) => [item.id, item])).values()]
    : []
  const text = workText(t)
  const counts = [
    summary.requests && text.summary(summary),
    text.breakdown(summary),
    summary.computer && text.computer(summary.computer),
    approvals.length && text.bots(approvals.length),
  ].filter(Boolean).join(' · ')
  return { summary, approvals, text, counts }
}
