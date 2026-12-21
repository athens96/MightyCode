import { createRoot } from 'react-dom/client'
import { App } from './App'
import { language, loadLabels } from './i18n'
import './style.css'
import { restore } from './theme'

document.documentElement.lang = language
void restore()
const root = document.getElementById('root')
// The words first, so the first render is in the page's language. A file that cannot load still shows the page.
if (root) void loadLabels().catch(() => {}).finally(() => createRoot(root).render(<App />))
