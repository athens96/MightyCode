// The page's words, loaded before every test file as main.tsx loads them before the first render (MC-514).
import { loadLabels } from '../src/i18n'

await loadLabels()
