import type { BrowserWord } from '../../native/windows/web/src/i18n/browser'

type Labels = Readonly<Record<string, string>>
// One file per language (vite.config.mts); the page loads its own before the first render.
const files: Record<string, () => Promise<{ default: Labels }>> = {
  en: () => import('virtual:app-labels/en'),
  ko: () => import('virtual:app-labels/ko'),
  ja: () => import('virtual:app-labels/ja'),
  zh: () => import('virtual:app-labels/zh'),
}
const languages = Object.keys(files)
export function selectLanguage(preferences: readonly string[]) {
  for (const preference of preferences) {
    const code = preference.toLowerCase().split('-')[0]
    if (code && languages.includes(code)) return code
  }
  return 'en'
}
export const language = selectLanguage(
  typeof navigator === 'undefined' ? [] : [navigator.language, ...(navigator.languages ?? [])],
)
let labels: Labels = {}
let loading: Promise<void> | undefined
/** The page language's words. Until they arrive, a word shows as its key. */
export function loadLabels() {
  loading ??= files[language]!().then((file) => {
    labels = file.default
  })
  return loading
}

export type Word = BrowserWord
export function w(key: Word, values?: Record<string, string>) {
  return t(key, values)
}
export function t(key: string, values?: Record<string, string>) {
  const label = labels[key] ?? key
  return label.replace(/\{(\w+)\}/g, (_, name: string) => values?.[name] ?? '')
}

let dateFormatter: Intl.DateTimeFormat | undefined
export function date(time: number | string | undefined) {
  if (!time) return '—'
  const value = new Date(time)
  if (!Number.isFinite(value.getTime())) return '—'
  dateFormatter ??= new Intl.DateTimeFormat(language, { dateStyle: 'short', timeStyle: 'short' })
  return dateFormatter.format(value)
}
