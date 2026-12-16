import { createRoot } from 'react-dom/client'
import { App } from './App'
import { language } from './i18n'
import './style.css'

document.documentElement.lang = language
const root = document.getElementById('root')
if (root) createRoot(root).render(<App />)
