import { summarizeWork, workText } from '../../mobile/src/api/my-work'
import type { BotRead } from './botData'
import type { Shown } from './desk'
import { t } from './i18n'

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
