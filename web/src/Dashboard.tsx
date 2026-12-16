import { Loops } from './Loops'
import { Bots } from './Bots'
import { sections } from './Shell'
import { w } from './i18n'
import { Workspaces } from './Workspaces'
import type {Screen} from './ui'

export function content(screen:Screen){
  switch(screen.route.section){
    case 'loops':return <Loops screen={screen}/>
    case 'bots':return <Bots screen={screen}/>
    case 'workspaces':return <Workspaces screen={screen}/>
    default:return <section className="empty"><h2>{sections[screen.route.section].title}</h2><p>{w('noResults')}</p></section>
  }
}
