// Mount the actual production entry in a separate DOM per language. No public service or real browser is used.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import { setTimeout as wait } from 'node:timers/promises'
import { productionPage } from './dom.mjs'
import { browserLabels } from '../../native/windows/web/src/i18n/browser.ts'

const locales = ['en-US', 'ko-KR', 'ja-JP', 'zh-CN']
const language = process.argv[2]
const assets = new URL('../dist/assets/', import.meta.url)
const localeOf = (code) => JSON.parse(readFileSync(new URL('../../locales/' + code.split('-')[0] + '.json', import.meta.url), 'utf8'))
if (!language) {
  // MC-514: the first file holds no language's words; each language's are a file of their own.
  const files = readdirSync(assets)
  const entry = readFileSync(new URL(files.find((file) => /^index-[\w-]+\.js$/.test(file)), assets), 'utf8')
  for (const code of locales) {
    const locale = localeOf(code)
    const words = browserLabels(locale)
    const own = files.filter((file) => file.startsWith('words-' + code.split('-')[0] + '-'))
    assert.equal(own.length, 1, code)
    const labels = readFileSync(new URL(own[0], assets), 'utf8')
    assert.ok(labels.includes(words.authOffline), code)
    for (const [key, label] of Object.entries(locale)) {
      if (key.startsWith('myWork.')) assert.ok(labels.includes(label), code + ' missing ' + key)
    }
    assert.ok(!entry.includes(words.authOffline), code + ' words in the first file')
  }
  // What the first page loads holds no relay cipher, Edwards curve or JSON Schema output: those load later or never.
  const page = readFileSync(new URL('../dist/index.html', import.meta.url), 'utf8')
  const first = Array.from(page.matchAll(/(?:src|href)="\/assets\/([\w.-]+\.js)"/g), (match) =>
    readFileSync(new URL(match[1], assets), 'utf8'),
  ).join('\n')
  for (const text of ['expand 32-byte k', 'mightyclaude-relay', 'bad point: equation', 'draft-2020-12'])
    assert.ok(!first.includes(text), text + ' in the first page')
  for (const code of locales) execFileSync(process.execPath, [import.meta.filename, code], { stdio: 'inherit' })
} else {
  assert.ok(locales.includes(language))
  const words = browserLabels(localeOf(language))
  // Which files the page loads: its own language's words only, and the relay only once it is needed.
  const loaded = []
  const chunks = []
  registerHooks({
    resolve(specifier, context, next) {
      const resolved = next(specifier, context)
      const name = resolved.url.split('/').pop()
      if (resolved.url.startsWith(assets.href)) chunks.push(name)
      if (resolved.url.startsWith(assets.href) && name.startsWith('words-')) loaded.push(name.split('-')[1])
      return resolved
    },
  })
  const { window, document, preload, load } = productionPage(language)
  const script = document.querySelector('script').getAttribute('src')
  assert.ok(preload('file://' + script))
  assert.ok(preload('file:///C:' + script))
  assert.equal(preload('file:///C:/elsewhere' + script), undefined)
  assert.equal(preload('file://' + script, { method: 'POST' }), undefined)
  const attempts = []
  let opened = 0
  Object.assign(globalThis, {
    WebSocket: class {
      constructor() {
        opened++
        throw Error('Unexpected relay connection')
      }
    },
    async fetch(path, args) {
      const asset = preload(path, args)
      if (asset) return asset
      attempts.push([path, args?.method, args?.credentials])
      return new Response(null, { status: 503 })
    },
  })
  const visible = async (text) => {
    for (let i = 0; i < 100; i++) {
      if (document.body.textContent.includes(text)) return
      await wait(10)
    }
    throw Error('Missing screen content for ' + language)
  }
  try {
    await load()
    await visible(words.authOffline)
    assert.equal(document.documentElement.lang, language.split('-')[0])
    assert.equal(document.querySelector('h1')?.textContent, words.first)
    const buttons = Array.from(document.querySelectorAll('button'), (b) => b.textContent)
    assert.ok(buttons.includes(words.googleLogin))
    assert.ok(buttons.includes(words.login))
    assert.ok(!chunks.some((name) => name.startsWith('relay')), 'the relay loaded with the first page')
    const toggle = Array.from(document.querySelectorAll('summary')).find((el) => el.textContent === words.oneTime)
    assert.ok(toggle)
    toggle.click()
    const field = document.querySelector('input[name=details]')
    assert.equal(field.type, 'password')
    assert.equal(field.autocomplete, 'off')
    field.value = 'invalid-test-invitation'
    field.form.requestSubmit()
    await visible(words.invalid)
    assert.equal(field.value, '')
    assert.equal(window.location.href, 'https://studio.example.test/')
    assert.equal(window.history.length, 1)
    assert.equal(window.localStorage.length + window.sessionStorage.length, 0)
    // MC-508: a build with a release ID also asks for `/` headers to find a newer build, without cookies.
    const updates = attempts.filter(([path, method]) => path === '/' && method === 'HEAD')
    assert.ok(updates.every(([, , credentials]) => credentials === 'omit'))
    assert.deepEqual(
      attempts.filter((attempt) => !updates.includes(attempt)),
      [['/api/profile', 'POST', 'same-origin']],
    )
    assert.deepEqual(loaded, [language.split('-')[0]])
    assert.equal(opened, 0)
    console.log(language, 'production entry, account outage and private invitation input passed')
  } finally {
    window.close()
  }
}
