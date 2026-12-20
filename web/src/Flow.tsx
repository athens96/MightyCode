// The flow view: the desktop app's Mighty view (diagram and timeline, mighty/MightyView.tsx) drawn by the desktop's own
// components inside a web host (flowHost.ts). Loaded on its own (Conversation.tsx), so the first page stays small.
import 'virtual:desk-tokens.css'
import './flowReset.css'
import '../../native/windows/web/src/styles.css'
import '../../native/windows/web/src/shell/shell.css'
import '../../native/windows/web/src/conversation/conversation.css'
import '../../native/windows/web/src/cards/cards.css'
import '../../native/windows/web/src/mighty/mighty.css'
import '../../native/windows/web/src/pending/pending.css'
import '../../native/windows/web/src/dialogs/dialog.css'
import './flow.css'
import { useEffect, useState, useSyncExternalStore } from 'react'
import { ServicesContext, useStoreSelector } from '../../native/windows/web/src/app/context'
import { ErrorBoundary } from '../../native/windows/web/src/app/ErrorBoundary'
import { MightyView, useShownSession } from '../../native/windows/web/src/mighty/MightyView'
import type { Translate } from '../../native/windows/web/src/i18n/locale'
import type { RunSession } from '../../native/windows/web/src/store/models'
import { FlowHost, translate } from './flowHost'
import type { Flow } from './flowData'

// The words of the page's language only, each language a file of its own (flowBuild.mts).
const words: Record<string, () => Promise<{ default: Readonly<Record<string, string>> }>> = {
  en: () => import('virtual:flow-labels/en'),
  ko: () => import('virtual:flow-labels/ko'),
  ja: () => import('virtual:flow-labels/ja'),
  zh: () => import('virtual:flow-labels/zh'),
}
const lookups = new Map<string, Translate>()
async function lookup(language: string): Promise<Translate> {
  const known = lookups.get(language)
  if (known) return known
  const made = translate((await (words[language] ?? words.en!)()).default)
  lookups.set(language, made)
  return made
}

// The desktop's sheets pick their colours by <html data-theme>; the web follows the system's choice.
const dark = typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : undefined
const scheme = () => (dark?.matches ? 'dark' : 'light')
if (typeof document !== 'undefined') document.documentElement.dataset.theme = scheme()
function subscribe(change: () => void) {
  dark?.addEventListener('change', change)
  return () => dark?.removeEventListener('change', change)
}

type Props = { paneId: string; reply: Flow; language: string }
export default function FlowView(props: Props) {
  const [t, setT] = useState(() => lookups.get(props.language))
  useEffect(() => {
    let live = true
    void lookup(props.language).then((made) => {
      if (live) setT(() => made)
    })
    return () => {
      live = false
    }
  }, [props.language])
  return t ? <Host {...props} t={t} /> : null
}

function Host({ paneId, reply, t }: Props & { t: Translate }) {
  const [host] = useState(() => {
    const made = new FlowHost(paneId, t)
    made.show(reply)
    return made
  })
  const theme = useSyncExternalStore(subscribe, scheme, scheme)
  useEffect(() => {
    document.documentElement.dataset.theme = theme
  }, [theme])
  useEffect(() => host.show(reply), [host, reply])
  return (
    <ServicesContext.Provider value={host.services}>
      <div className="desk-flow" data-testid="desk-flow">
        <ErrorBoundary scope="pane">
          <Pane paneId={paneId} />
        </ErrorBoundary>
      </div>
    </ServicesContext.Provider>
  )
}

function Pane({ paneId }: { paneId: string }) {
  const session = useStoreSelector((state) => state.snapshot?.sessions.find((pane) => pane.id === paneId))
  return session ? <Shown session={session} /> : null
}

function Shown({ session }: { session: RunSession }) {
  return <MightyView session={useShownSession(session)} />
}
