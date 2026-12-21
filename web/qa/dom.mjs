// Node process per page. No cookies, OS credentials or browser profile are used.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { JSDOM } from 'jsdom'

export function productionPage(language) {
  const output = resolve(import.meta.dirname, '../dist')
  const page = new JSDOM(readFileSync(resolve(output, 'index.html'), 'utf8'), {
    url: 'https://studio.example.test/',
    pretendToBeVisual: true,
  })
  const { window } = page
  const { document } = window
  const scripts = document.querySelectorAll('script')
  assert.equal(scripts.length, 1)
  const entry = scripts[0].getAttribute('src')
  assert.match(entry, /^\/assets\/index-[\w-]+\.js$/)
  const preloads = Array.from(document.querySelectorAll('link[rel=modulepreload]'), (link) => link.href)
  // The production entry uses import.meta.url to preload the relay chunks on demand.
  function preload(path, args) {
    if (typeof path !== 'string' || args?.body != null || (args?.method ?? 'GET') !== 'GET') return
    // Keep only the asset path, including when Node resolves a URL on a Windows drive.
    const file = preloads.includes(path)
      ? new URL(path).pathname
      : /^file:\/\/(?:\/[a-zA-Z]:)?(\/assets\/[\w-]+\.js)$/.exec(path)?.[1]
    if (!file) return
    assert.match(file, /^\/assets\/[\w-]+\.js$/)
    return new Response(readFileSync(resolve(output, file.slice(1))), { headers: { 'Content-Type': 'text/javascript' } })
  }
  Object.defineProperty(window.navigator, 'language', { value: language })
  Object.defineProperty(window.navigator, 'locks', { value: { request: (_name, task) => task() } })
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: window.navigator })
  Object.assign(globalThis, {
    window,
    document,
    location: window.location,
    FormData: window.FormData,
    MutationObserver: window.MutationObserver,
    BroadcastChannel: undefined,
    HTMLElement: window.HTMLElement,
    Node: window.Node,
    localStorage: window.localStorage,
    sessionStorage: window.sessionStorage,
  })
  return { window, document, preload, load: () => import(pathToFileURL(resolve(output, entry.slice(1))).href) }
}
