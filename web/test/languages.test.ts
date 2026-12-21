import { expect, test, vi } from 'vitest'
import { browserLabels } from '../../native/windows/web/src/i18n/browser'
import ko from '../../locales/ko.json'
import en from '../../locales/en.json'
import ja from '../../locales/ja.json'
import zh from '../../locales/zh.json'
import { selectLanguage } from '../src/i18n'

test('choose the first supported browser language', () => {
  expect(selectLanguage(['fr-CA', 'ko-KR', 'en'])).toBe('ko')
  expect(selectLanguage(['zh-Hant-HK', 'ko'])).toBe('zh')
  expect(selectLanguage(['ja', 'en-US'])).toBe('ja')
  expect(selectLanguage(['en-us', 'ja'])).toBe('en')
  expect(selectLanguage(['de', 'fr'])).toBe('en')
  expect(selectLanguage([])).toBe('en')
})

test('the active language picks its configured bundle on any build machine', async () => {
  try {
    for (const [code, catalogue] of Object.entries({ en, ko, ja, zh })) {
      vi.stubGlobal('navigator', { language: 'fr', languages: ['fr', code] })
      vi.resetModules()
      const { language, loadLabels, w } = await import('../src/i18n')
      expect(language).toBe(code)
      // Only the page's language is loaded, before the first render (MC-514).
      expect(w('first')).toBe('first')
      await loadLabels()
      expect(w('first')).toBe(catalogue['web.client.first'])
      expect(w('googleLogin')).toBe(catalogue['web.client.googleLogin'])
    }
  } finally {
    vi.unstubAllGlobals()
    vi.resetModules()
  }
})

test('the standalone build needs every browser label and reads only shared or web keys', () => {
  for (const catalogue of [ko, en, ja, zh]) {
    const labels = browserLabels(catalogue)
    expect(labels.web).toBe(catalogue['settings.web.tab'])
    expect(labels.send).toBe(catalogue['composer.send.name'])
    expect(labels.login).toBe(catalogue['web.client.login'])
    expect(labels.revoked).toBe(catalogue['web.client.revoked'])
    expect(Object.values(labels).every((label) => label.trim().length > 0)).toBe(true)
    expect(() => browserLabels({ ...catalogue, 'web.client.revoked': '' })).toThrow(/web\.client\.revoked/)
  }
})
