// The flow view: the desktop app's Mighty view (diagram and timeline, mighty/MightyView.tsx) drawn by the desktop's own
// components inside a web host (flowHost.ts). Loaded on its own (Conversation.tsx), so the first page stays small.
import './deskStyles'
import '../../native/windows/web/src/cards/cards.css'
import '../../native/windows/web/src/mighty/mighty.css'
import '../../native/windows/web/src/pending/pending.css'
import '../../native/windows/web/src/dialogs/dialog.css'
import { useEffect, useState } from 'react'
import { ServicesContext, useStoreSelector } from '../../native/windows/web/src/app/context'
import { ErrorBoundary } from '../../native/windows/web/src/app/ErrorBoundary'
import { MightyView, useShownSession } from '../../native/windows/web/src/mighty/MightyView'
import type { Translate } from '../../native/windows/web/src/i18n/locale'
import type { RunSession } from '../../native/windows/web/src/store/models'
import { translate } from './deskPage'
import { FlowHost } from './flowHost'
import { flowWords, type Flow } from './flowData'

const lookups = new Map<string, Translate>()
async function lookup(language: string): Promise<Translate> {
  const known = lookups.get(language)
  if (known) return known
  const made = translate((await flowWords(language)).default)
  lookups.set(language, made)
  return made
}

type Props = {
  paneId: string
  reply: Flow
  language: string
  /** The view chosen in this tab. */
  onLook?: (mode: string) => void
  /** The computer sends only its own view: nothing to switch to. */
  fixed?: boolean
}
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

function Host({ paneId, reply, t, onLook, fixed }: Props & { t: Translate }) {
  const [host] = useState(() => {
    const made = new FlowHost(paneId, t)
    made.show(reply)
    return made
  })
  useEffect(() => host.show(reply), [host, reply])
  useEffect(() => {
    host.onLook = onLook
  }, [host, onLook])
  return (
    <ServicesContext.Provider value={host.services}>
      <div className="desk-flow" data-testid="desk-flow">
        <ErrorBoundary scope="pane">
          <Pane paneId={paneId} fixed={fixed} />
        </ErrorBoundary>
      </div>
    </ServicesContext.Provider>
  )
}

function Pane({ paneId, fixed }: Pick<Props, 'paneId' | 'fixed'>) {
  const session = useStoreSelector((state) => state.snapshot?.sessions.find((pane) => pane.id === paneId))
  return session ? <Shown session={session} fixed={fixed} /> : null
}

function Shown({ session, fixed }: { session: RunSession; fixed: boolean | undefined }) {
  return <MightyView session={useShownSession(session)} fixed={fixed} />
}
