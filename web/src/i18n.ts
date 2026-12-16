import { words } from './words'

declare const __APP_LABELS__: readonly Record<string, string>[]
const languages = ['en', 'ko', 'ja', 'zh']
export const language = typeof navigator === 'undefined' ? 'en' : (navigator.language.split('-')[0] ?? 'en')
const column = Math.max(0, languages.indexOf(language))

export type Word = keyof typeof words
export function w(key: Word) {
  return words[key][column] ?? words[key][0]
}
export function t(key: string, values?: Record<string, string>) {
  const label = __APP_LABELS__[column]?.[key] ?? __APP_LABELS__[0]?.[key] ?? key
  return label.replace(/\{(\w+)\}/g, (_, name: string) => values?.[name] ?? '')
}
export function date(time: number | string | undefined) {
  if (!time || !Number.isFinite(new Date(time).getTime())) return '—'
  return new Intl.DateTimeFormat(language, { dateStyle: 'short', timeStyle: 'short' }).format(new Date(time))
}
