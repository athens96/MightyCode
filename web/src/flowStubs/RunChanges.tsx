// The browser build's stand-in for 요청 변경 검토 (mighty/RunChanges.tsx): reviewing and reverting a request's edits acts on the
// computer's files, which the web never does, so the dialog never opens.
import type { RunChangesProps } from '../../../native/windows/web/src/mighty/RunChanges'

export function RunChanges(_: RunChangesProps) {
  return null
}
