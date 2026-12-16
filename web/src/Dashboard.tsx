import { Loops } from './Loops'
import { Bots } from './Bots'
import { Inbox } from './Inbox'
import { Workspaces } from './Workspaces'
import type { Screen } from './ui'

export function content(screen: Screen) {
  switch (screen.route.section) {
    case 'loops':
      return <Loops screen={screen} />
    case 'bots':
      return <Bots screen={screen} />
    case 'workspaces':
      return <Workspaces screen={screen} />
    case 'inbox':
      return <Inbox screen={screen} />
  }
}
