// The page's words, loaded before every test file as main.tsx loads them before the first render (MC-514).
import { loadLabels } from '../src/i18n'

await loadLabels()

// The input box measures its toolbar; jsdom has no layout, so it keeps the wide one.
if (typeof window !== 'undefined')
  window.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
