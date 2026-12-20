// The desktop's dialog sizes (dialogs/panelSize.ts) without web storage: a size a dialog is given is kept in this tab only.
import type { Size } from '../../../native/windows/web/src/dialogs/panelSize'

export * from '../../../native/windows/web/src/dialogs/panelSize'

const sizes = new Map<string, Size>()

export function loadSize(panel: string): Size | null {
  return sizes.get(panel) ?? null
}

export function saveSize(panel: string, size: Size): void {
  sizes.set(panel, { width: Math.round(size.width), height: Math.round(size.height) })
}
