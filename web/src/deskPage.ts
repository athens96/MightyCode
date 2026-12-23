// What the desktop's own components need of the page around them (app/context.ts AppServices), for every web screen drawn with
// them: the word lookup, a bridge answered in the page, and the two rules for what a computer sent: control characters are
// written out, and only web addresses open.
import { Bridge, type HostPort } from '../../native/windows/web/src/bridge/bridge'
import type { CallMessage, ResultMessage } from '../../native/windows/web/src/bridge/protocol'
import type { Translate } from '../../native/windows/web/src/i18n/locale'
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

export type Args = Record<string, unknown>

/** A desktop bridge whose calls `answer` settles in the page; none reaches the computer as it is. */
export function pageBridge(answer: (method: string, args: Args) => unknown): Bridge {
  let deliver: ((event: { data: unknown }) => void) | undefined
  const port: HostPort = {
    addEventListener(_type, listener) {
      deliver = listener
    },
    postMessage(message) {
      const call = message as CallMessage
      if (call?.kind !== 'call' || typeof call.id !== 'number') return
      const settle = (result: ResultMessage) => deliver?.({ data: result })
      const failed = (error: unknown) =>
        settle({ kind: 'result', id: call.id, ok: false, error: error instanceof Error ? error.message : String(error) })
      const done = (value: unknown) => settle({ kind: 'result', id: call.id, ok: true, value })
      // Answered after the caller holds its promise, as a host's answer would be.
      queueMicrotask(() => {
        try {
          const value = answer(call.method, (call.args ?? {}) as Args)
          if (value instanceof Promise) value.then(done, failed)
          else done(value)
        } catch (error) {
          failed(error)
        }
      })
    },
  }
  return new Bridge(port)
}
