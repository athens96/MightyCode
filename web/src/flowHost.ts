// What the desktop page's Mighty components expect around them (app/context.ts AppServices), made for the browser: a desktop
// Store holding just the one pane, a Bridge whose "host" answers in the page and never reaches the computer, and the
// desktop's lookup over the flow's words. What the diagram changes for itself (a size, the folded log, the shown view) is
// kept here, in this tab only, and drawn again over every reply from the computer.
import { Bridge, type HostPort } from '../../native/windows/web/src/bridge/bridge'
import type { CallMessage, ResultMessage } from '../../native/windows/web/src/bridge/protocol'
import type { AppServices } from '../../native/windows/web/src/app/context'
import type { Translate } from '../../native/windows/web/src/i18n/locale'
import { setBlockSize } from '../../native/windows/web/src/mighty/prefs'
import type { MightyPane } from '../../native/windows/web/src/mighty/types'
import type { AppSnapshot, GraphBlockSize, RunSession } from '../../native/windows/web/src/store/models'
import { Store } from '../../native/windows/web/src/store/store'
import type { Flow } from './flowData'
import { literal } from './ui'

/** The desktop's word lookup (i18n/locale.ts translator) over one catalogue: an unknown key reads as itself. */
export function translate(catalogue: Readonly<Record<string, string>>): Translate {
  return (key, subs) => {
    let value = catalogue[key] ?? key
    for (const [name, replacement] of Object.entries(subs ?? {})) value = value.split('{' + name + '}').join(String(replacement))
    return value
  }
}

/** Only web addresses open, in a new tab that cannot reach back to this page; a file, script or data address does nothing. */
export function openAddress(url: unknown): void {
  if (typeof url !== 'string') return
  let address: URL
  try {
    address = new URL(url)
  } catch {
    return
  }
  if (address.protocol !== 'https:' && address.protocol !== 'http:') return
  window.open(address.href, '_blank', 'noopener,noreferrer')
}

/** What the diagram changed in this tab: sizes, the folded log, the opened timeline groups, the chosen view. */
interface Local {
  presentation?: string
  blockSizes?: Record<string, GraphBlockSize> | null
  resultSize?: GraphBlockSize | null
  planSize?: GraphBlockSize | null
  logCollapsed?: boolean
  /** The run whose result files are open; null when closed. */
  resultFiles?: string | null
  flipped: Set<string>
}

/**
 * The reply with every bidi control character written out (`\u202E`), the way the conversation shows them (ui.tsx `literal`), so a
 * file name or a message cannot be disguised in the diagram. Keys too, so an id stays the same id. An untouched part is kept as it was.
 */
export function visible<T>(value: T): T {
  if (typeof value === 'string') return literal(value) as T
  if (Array.isArray(value)) {
    let copy: unknown[] | undefined
    value.forEach((item, index) => {
      const shown = visible(item)
      if (shown !== item) (copy ??= [...value])[index] = shown
    })
    return (copy ?? value) as T
  }
  if (value === null || typeof value !== 'object') return value
  let copy: Record<string, unknown> | undefined
  for (const [key, item] of Object.entries(value)) {
    const shownKey = literal(key)
    const shown = visible(item)
    if (shownKey === key && shown === item) continue
    copy ??= { ...(value as Record<string, unknown>) }
    if (shownKey !== key) delete copy[key]
    copy[shownKey] = shown
  }
  return (copy ?? value) as T
}

type Args = Record<string, unknown>
const size = (args: Args): GraphBlockSize | null =>
  typeof args.width === 'number' && typeof args.height === 'number' ? { width: args.width, height: args.height } : null

/** The calls the diagram makes for its own look, answered in the page. Every other call answers null and does nothing. */
export const localCalls = [
  'mightyVisible',
  'mightyExpand',
  'mightySaveSize',
  'mightySetPresentation',
  'mightyLogCollapsed',
  'mightyTimelineFlip',
  'mightyResultFiles',
  'openUrl',
] as const

/** A call the computer would answer by acting (copying through it, running a check): refused, so the dialog says it failed. */
const refused = new Set(['auditCopy', 'verifyRun', 'verifyAutoRepair', 'verifyScreenshot'])

export class FlowHost {
  readonly store = new Store()
  readonly bridge: Bridge
  readonly services: AppServices
  private reply: Flow | undefined
  /** The reply as it came, before `visible`. */
  private shown: Flow | undefined
  private readonly local: Local = { flipped: new Set() }

  constructor(
    readonly paneId: string,
    t: Translate,
  ) {
    const host = this
    const port: HostPort & { listener?: (event: { data: unknown }) => void } = {
      addEventListener(_type, listener) {
        port.listener = listener
      },
      postMessage(message) {
        const call = message as CallMessage
        if (call?.kind !== 'call' || typeof call.id !== 'number') return
        // Answered after the caller holds its promise, as a host's answer would be.
        queueMicrotask(() => {
          let result: ResultMessage
          try {
            result = { kind: 'result', id: call.id, ok: true, value: host.answer(call.method, (call.args ?? {}) as Args) }
          } catch (error) {
            result = { kind: 'result', id: call.id, ok: false, error: error instanceof Error ? error.message : String(error) }
          }
          port.listener?.({ data: result })
        })
      },
    }
    this.bridge = new Bridge(port)
    this.services = { bridge: this.bridge, store: this.store, t }
  }

  /** One call of the diagram's, answered here. */
  answer(method: string, args: Args): unknown {
    if (refused.has(method)) throw new Error('unavailable')
    if (args.paneId !== undefined && args.paneId !== this.paneId) return null
    switch (method) {
      case 'openUrl':
        openAddress(args.url)
        return null
      case 'mightySetPresentation':
        this.local.presentation = typeof args.mode === 'string' ? args.mode : 'diagram'
        this.draw()
        return null
      case 'mightySaveSize': {
        const pane = this.reply?.session
        const target = args.target
        if (target === 'result') this.local.resultSize = size(args)
        else if (target === 'plan') this.local.planSize = size(args)
        else if (typeof args.nodeId === 'string')
          this.local.blockSizes = setBlockSize(this.local.blockSizes !== undefined ? this.local.blockSizes : pane?.graphBlockSizes, args.nodeId, size(args))
        this.draw()
        return null
      }
      case 'mightyLogCollapsed':
        this.local.logCollapsed = args.collapsed === true
        this.draw()
        return null
      case 'mightyTimelineFlip':
        if (typeof args.runId === 'string') {
          if (!this.local.flipped.delete(args.runId)) this.local.flipped.add(args.runId)
          this.draw()
        }
        return null
      case 'mightyResultFiles': {
        // As the host's result_files: a run whose result names files opens, or closes when it is the one open; no run closes.
        const inputs = this.reply?.mighty.inputs
        const open = this.local.resultFiles !== undefined ? this.local.resultFiles : (inputs?.resultFilesRunID ?? null)
        const next =
          typeof args.runId !== 'string' ? null : (inputs?.files?.[args.runId]?.length ?? 0) > 0 ? (open === args.runId ? null : args.runId) : open
        if (next === open) return null
        this.local.resultFiles = next
        this.draw()
        return null
      }
      default:
        return null
    }
  }

  /** A reply from the computer: the pane and its model, with what this tab changed drawn over them. */
  show(reply: Flow): void {
    if (reply === this.shown) return
    this.shown = reply
    this.reply = visible(reply)
    this.draw()
  }

  private draw(): void {
    const reply = this.reply
    if (!reply) return
    const { local } = this
    const session: RunSession = {
      ...reply.session,
      logs: reply.session.logs ?? [],
      settings: reply.session.settings ?? ({} as RunSession['settings']),
      draft: reply.session.draft ?? '',
      graphRuns: reply.session.graphRuns ?? [],
      ...(local.presentation !== undefined ? { graphViewMode: local.presentation } : {}),
      ...(local.blockSizes !== undefined ? { graphBlockSizes: local.blockSizes ?? undefined } : {}),
      ...(local.resultSize !== undefined ? { graphResultSize: local.resultSize ?? undefined } : {}),
      ...(local.planSize !== undefined ? { graphPlanSize: local.planSize ?? undefined } : {}),
      ...(local.logCollapsed !== undefined ? { flowLogCollapsed: local.logCollapsed } : {}),
    }
    const model = reply.mighty
    const log = model.inputs?.log
    let inputs = model.inputs
    if (inputs && log && local.logCollapsed !== undefined) inputs = { ...inputs, log: { ...log, collapsed: local.logCollapsed } }
    if (inputs && local.resultFiles !== undefined) {
      const { resultFilesRunID: _, ...rest } = inputs
      inputs = local.resultFiles !== null ? { ...rest, resultFilesRunID: local.resultFiles } : rest
    }
    const timeline =
      model.timeline && local.flipped.size > 0
        ? model.timeline.map((group) => (local.flipped.has(group.runId) ? { ...group, open: !group.open } : group))
        : model.timeline
    const before = this.store.getState().mighty[this.paneId]?.blocks ?? {}
    const removed = Object.keys(before).filter((id) => !(id in model.blocks))
    const snapshot = {
      version: 1,
      workspaces: [{ id: session.workspaceId, name: '', path: '', createdAt: session.createdAt ?? '' }],
      sessions: [session],
      activeWorkspaceId: session.workspaceId,
      activeSessionId: session.id,
      layout: 'single',
      theme: document.documentElement.dataset.theme ?? 'dark',
      sidebarWidth: 0,
      sidebarCollapsed: true,
      statusLineEnabled: false,
      completionNotificationsEnabled: false,
      claudeDirectUsageLookupEnabled: false,
      appUpdateAutoCheck: false,
    } as unknown as AppSnapshot
    this.store.batch(() => {
      this.store.dispatch({ kind: 'snapshot', snapshot })
      this.store.dispatch({
        kind: 'mighty',
        paneId: this.paneId,
        blocks: model.blocks as MightyPane['blocks'] as Record<string, MightyPane['blocks'][string]>,
        removed,
        ...(inputs ? { inputs } : {}),
        older: [...model.older],
        ...(timeline ? { timeline: [...timeline] } : {}),
      })
    })
  }
}
