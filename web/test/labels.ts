// The page's words, loaded before every test file as main.tsx loads them before the first render (MC-514).
import { configure } from '@testing-library/dom'
import { vi } from 'vitest'
import { loadLabels } from '../src/i18n'

await loadLabels()

// A screen's lazy file can take longer than the default second on a busy machine. Only a test that fails waits this long.
configure({ asyncUtilTimeout: 10_000 })
vi.setConfig({ testTimeout: 30_000 })

// The input box measures its toolbar; jsdom has no layout, so it keeps the wide one.
if (typeof window !== 'undefined')
  window.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
