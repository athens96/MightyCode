import { createRoot } from 'react-dom/client'
import { Desk } from './desk'
import { Shell } from './Shell'
import { Failure } from './protocol'
import { language, w } from './i18n'
import './style.css'

const desk = new Desk(async () => { throw new Failure('unsupported') })
document.documentElement.lang = language
const root = document.getElementById('root')
if (root) createRoot(root).render(<Shell desk={desk} computers={[]} start={<h2>{w('add')}</h2>}
  content={() => <p>{w('empty')}</p>}/>)
