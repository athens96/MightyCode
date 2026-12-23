// The words of the desktop's loop and bot screens in the page's language, a file of its own (flowBuild.mts) that comes with them.
import type { Translate } from '../../native/windows/web/src/i18n/locale'
import { translate } from './deskPage'
import { language } from './i18n'

const files: Record<string, () => Promise<{ default: Readonly<Record<string, string>> }>> = {
  en: () => import('virtual:desk-labels/en'),
  ko: () => import('virtual:desk-labels/ko'),
  ja: () => import('virtual:desk-labels/ja'),
  zh: () => import('virtual:desk-labels/zh'),
}
let words: Translate = (key) => key
let loading: Promise<void> | undefined
/** Read before the first of these screens is drawn (Dashboard.tsx). */
export function loadDeskWords() {
  loading ??= files[language]!().then(
    (file) => {
      words = translate(file.default)
    },
    (error: unknown) => {
      loading = undefined
      throw error
    },
  )
  return loading
}
export const deskWords: Translate = (key, values) => words(key, values)
