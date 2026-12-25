// The real web client (web/src) on a made-up computer, for the film's phone and browser pictures. capture.mjs serves it and sets window.film.
import { createRoot } from 'react-dom/client'
import { Desk } from '../../web/src/desk'
import { Shell } from '../../web/src/Shell'
import { content, sidebar } from '../../web/src/Dashboard'
import { computer } from '../../web/src/protocol'
import { language, loadLabels } from '../../web/src/i18n'
import type { Route } from '../../web/src/ui'
import '../../web/src/style.css'
import '../../web/src/theme'

declare global {
  interface Window {
    film: { computer: unknown; replies: Record<string, unknown>; route: Route }
  }
}

const { film } = window
const host = computer.parse(film.computer)
const desk = new Desk(async () => ({
  device: 'film',
  close() {},
  async request(_method, path) {
    const reply = film.replies[path.split('?')[0]!]
    if (!reply) throw new Error('no reply for ' + path)
    return reply
  },
}))
document.documentElement.lang = language
await loadLabels()
desk.routes.set(host.serverId, film.route)
void desk.select(host)
createRoot(document.getElementById('root')!).render(<Shell desk={desk} computers={[host]} start={null} content={content} sidebar={sidebar} />)
