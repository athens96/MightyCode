import type { BrowserWord } from '../../native/windows/web/src/i18n/browser'

declare const __APP_LABELS__: readonly Record<string, string>[]
const languages = ['en', 'ko', 'ja', 'zh']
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
const column = languages.indexOf(language)

export type Word = BrowserWord
export function w(key: Word, values?: Record<string, string>) {
  return t(key, values)
}
export function t(key: string, values?: Record<string, string>) {
  const label = __APP_LABELS__[column]?.[key] ?? __APP_LABELS__[0]?.[key] ?? key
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
