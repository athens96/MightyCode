import { createRoot } from 'react-dom/client'
import { App } from './App'
import { language } from './i18n'
import './style.css'
import { restore } from './theme'

document.documentElement.lang = language
void restore()
const root = document.getElementById('root')
if (root) createRoot(root).render(<App />)
