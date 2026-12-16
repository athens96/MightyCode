import { afterEach, expect, test, vi } from 'vitest'
import { date, language } from '../src/i18n'

afterEach(() => vi.restoreAllMocks())

test('a full conversation shares a date formatter and keeps localized times and placeholders', () => {
  const local = new Intl.DateTimeFormat(language, { dateStyle: 'short', timeStyle: 'short' })
  const times = Array.from({ length: 400 }, (_, i) => Date.UTC(2026, 11, 16, 6, i))
  const formatter = vi.spyOn(Intl, 'DateTimeFormat')
  const labels = times.map((time, i) => date(i % 2 ? new Date(time).toISOString() : time))

  expect(labels).toEqual(times.map((time) => local.format(time)))
  expect([undefined, '', 'invalid', 0, NaN].map(date)).toEqual(['—', '—', '—', '—', '—'])
  expect(formatter.mock.calls.length).toBeLessThanOrEqual(1)
})
