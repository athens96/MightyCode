// The browser build's stand-in for the desktop's Shiki tokenizer (conversation/shikiCore.ts): the web ships no grammars, so a
// reply's fenced code stays plain text.
import type { CodeRun } from '../../../native/windows/web/src/conversation/codeHighlight'

export async function prepareShiki(): Promise<boolean> {
  return false
}
export function tokenizeLoadedSync(): CodeRun[][] | null {
  return null
}
export async function tokenizeWithShiki(): Promise<CodeRun[][] | null> {
  return null
}
