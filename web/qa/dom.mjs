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
    Element: window.Element,
    HTMLElement: window.HTMLElement,
    HTMLButtonElement: window.HTMLButtonElement,
    HTMLTextAreaElement: window.HTMLTextAreaElement,
    CustomEvent: window.CustomEvent,
    getComputedStyle: window.getComputedStyle,
    requestAnimationFrame: window.requestAnimationFrame,
    // The input box measures its toolbar; a DOM without layout keeps the wide one.
    ResizeObserver: class {
      observe() {}
      disconnect() {}
    },
    Node: window.Node,
    localStorage: window.localStorage,
    sessionStorage: window.sessionStorage,
  })
  // Node's sockets need Node's own `Event`, so one the page makes becomes the DOM's here.
  const dispatch = window.dispatchEvent.bind(window)
  window.dispatchEvent = (event) => dispatch(event instanceof window.Event ? event : new window.Event(event.type))
  // The page waits for a screen's style sheet before it draws the screen; this DOM fetches none.
  new window.MutationObserver((changes) => {
    for (const { addedNodes } of changes)
      for (const node of addedNodes) if (node.localName === 'link' && node.rel === 'stylesheet') node.dispatchEvent(new window.Event('load'))
  }).observe(document.head, { childList: true })
  return { window, document, preload, load: () => import(pathToFileURL(resolve(output, entry.slice(1))).href) }
}
