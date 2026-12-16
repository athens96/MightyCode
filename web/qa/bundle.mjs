// Mount the actual production entry in a separate DOM per language. No public service or real browser is used.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { setTimeout as wait } from 'node:timers/promises'
import { productionPage } from './dom.mjs'
import { words } from '../src/words.ts'

const locales = ['en-US', 'ko-KR', 'ja-JP', 'zh-CN']
const language = process.argv[2]
if (!language) {
  for (const code of locales) execFileSync(process.execPath, [import.meta.filename, code], { stdio: 'inherit' })
} else {
  const index = locales.indexOf(language)
  assert.ok(index >= 0)
  const { window, document, preload, load } = productionPage(language)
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
      if (path === preload) return new Response(null, { status: 200 })
      attempts.push([path, args.method, args.credentials])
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
    await visible(words.authOffline[index])
    assert.equal(document.documentElement.lang, language.split('-')[0])
    assert.equal(document.querySelector('h1')?.textContent, words.first[index])
    const buttons = Array.from(document.querySelectorAll('button'), (b) => b.textContent)
    assert.ok(buttons.includes(words.signup[index]))
    assert.ok(buttons.includes(words.login[index]))
    const toggle = Array.from(document.querySelectorAll('summary')).find(
      (el) => el.textContent === words.oneTime[index],
    )
    assert.ok(toggle)
    toggle.click()
    const field = document.querySelector('input[name=details]')
    assert.equal(field.type, 'password')
    assert.equal(field.autocomplete, 'off')
    field.value = 'invalid-test-invitation'
    field.form.requestSubmit()
    await visible(words.invalid[index])
    assert.equal(field.value, '')
    assert.equal(window.location.href, 'https://studio.example.test/')
    assert.equal(window.history.length, 1)
    assert.equal(window.localStorage.length + window.sessionStorage.length, 0)
    assert.deepEqual(attempts, [['/api/profile', 'POST', 'same-origin']])
    assert.equal(opened, 0)
    console.log(language, 'production entry, account outage and private invitation input passed')
  } finally {
    window.close()
  }
}
