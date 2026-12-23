// What the web's loop and bot screens (Loops.tsx, Bots.tsx) share: the desktop's own components stand in a box of the desktop's looks
// (flowBuild.mts), with a store filled from the computer's replies and a bridge answered here. A control for something this
// browser may not do is left out by the desktop's `Offers`; one it may not do now is drawn disabled.
import './deskStyles'
// Sheets the desktop's page loads for every screen, not the components drawn here: the status dots, and the marks of a sidebar row.
import '../../native/windows/web/src/mighty/mighty.css'
import '../../native/windows/web/src/pane/worktree.css'
import '../../native/windows/web/src/dialogs/dialog.css'
import './deskScreen.css'
import { useCallback, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { ServicesContext, type AppServices } from '../../native/windows/web/src/app/context'
import { ErrorBoundary } from '../../native/windows/web/src/app/ErrorBoundary'
import { OffersContext, type Offers } from '../../native/windows/web/src/app/offers'
import type { PushMessage } from '../../native/windows/web/src/bridge/protocol'
import { DialogShell } from '../../native/windows/web/src/dialogs/DialogShell'
import { Icon as DeskIcon } from '../../native/windows/web/src/icons/Icon'
import { MenuHost } from '../../native/windows/web/src/shell/parts'
import { Store } from '../../native/windows/web/src/store/store'
import { pageBridge, type Args } from './deskPage'
import { deskWords } from './deskWords'
import { w, type Word } from './i18n'
import { reason } from './protocol'
import { Back, Listing, useFocusReturn, useTask } from './ui'

/** A desktop store holding `messages`, kept to them. */
export function useDeskStore(messages: readonly PushMessage[]): Store {
  const [store] = useState(() => new Store())
  const held = useRef<readonly PushMessage[]>(undefined)
  const fill = () => {
    if (held.current === messages) return
    held.current = messages
    store.batch(() => messages.forEach((message) => store.dispatch(message)))
  }
  // Filled before the first drawing, then after each reply.
  if (!held.current) fill()
  useLayoutEffect(fill)
  return store
}

/** The desktop's services over `store`; every host call goes to `answer`, as it stands when the call comes. */
export function useDeskServices(store: Store, answer: (method: string, args: Args) => unknown): AppServices {
  const latest = useRef(answer)
  latest.current = answer
  const [bridge] = useState(() => pageBridge((method, args) => latest.current(method, args)))
  return useMemo(() => ({ bridge, store, t: deskWords }), [bridge, store])
}

export function DeskBox({ services, offers, children }: { services: AppServices; offers: Offers; children: ReactNode }) {
  return (
    <ServicesContext.Provider value={services}>
      <OffersContext.Provider value={offers}>
        <div className="desk-flow">
          <MenuHost>
            <ErrorBoundary scope="pane">{children}</ErrorBoundary>
          </MenuHost>
        </div>
      </OffersContext.Provider>
    </ServicesContext.Provider>
  )
}

type ListProps = { services: AppServices; offers: Offers; title: string; notes: ReactNode; children: (search: string) => ReactNode }
/** The desktop sidebar's search and list, in the web's list column. */
export function DeskList({ services, offers, title, notes, children }: ListProps) {
  const [search, find] = useState('')
  const placeholder = deskWords('sidebar.searchPlaceholder')
  return (
    <Listing className="deskListing">
      <h2>{title}</h2>
      <div className="deskList">
        {notes}
        <DeskBox services={services} offers={offers}>
          <div className="sidebar">
            <div className="sidebar-search">
              <DeskIcon name="search" size={14} weight={2} />
              <input
                type="search"
                placeholder={placeholder}
                aria-label={placeholder}
                value={search}
                onChange={(event) => find(event.target.value)}
              />
            </div>
            <div className="sidebar-list">{children(search)}</div>
          </div>
        </DeskBox>
      </div>
    </Listing>
  )
}

/** The desktop's detail under the web's own bar: Back (where the list is hidden), what this page adds, and what the last request came to. */
export function DeskDetail({ back, bar, services, offers, children }: Omit<ListProps, 'title' | 'notes' | 'children'> & { back: () => void; bar: ReactNode; children: ReactNode }) {
  return (
    <div className="deskDetail">
      <div className="deskBar">
        <Back onClick={back} />
        {bar}
      </div>
      <DeskBox services={services} offers={offers}>
        {children}
      </DeskBox>
    </div>
  )
}

/**
 * One request to the computer at a time. The promise fails with the problem in words, for a desktop screen that shows it where it
 * happened; with `told`, the page says it instead.
 */
export function useSend(told: boolean) {
  const task = useTask()
  const send = (work: () => Promise<Word | void>) =>
    new Promise<void>((resolve, reject) => {
      void task
        .run(async () => {
          try {
            return await work()
          } catch (error) {
            reject(new Error(w(reason(error))))
            if (told) throw error
          }
        })
        .then(resolve)
    })
  return { ...task, send }
}

type Question = { title: string; body?: string; danger?: boolean; method: string; id: string }
/** The desktop's alert before a request that starts, stops or changes something. Cancel has the focus and Escape cancels. */
export function useAsk(services: AppServices, offers: Offers, host: string, busy: boolean, fallback?: () => HTMLElement | null) {
  const [open, set] = useState<Question & { settle: (yes: boolean) => void }>()
  const back = useFocusReturn(!open && !busy, fallback)
  const ask = useCallback(
    (question: Question) => {
      back()
      return new Promise<boolean>((settle) => set({ ...question, settle }))
    },
    [back],
  )
  const close = (yes: boolean) => {
    open?.settle(yes)
    // Closed after the caller has the answer: its button is enabled again by then, or the request is under way, so focus can return.
    setTimeout(() => set(undefined))
  }
  const dialog =
    open &&
    createPortal(
      <ServicesContext.Provider value={services}>
        <DialogShell
          kind="alert"
          label={open.title}
          title={open.title}
          subtitle={host}
          onCancel={() => close(false)}
          testId="desk-ask"
          buttons={
            <>
              <button type="button" className="btn" data-autofocus onClick={() => close(false)}>
                {w('cancel')}
              </button>
              <button
                type="button"
                className={'btn ' + (open.danger ? 'danger' : 'primary')}
                disabled={offers.off(open.method, open.id)}
                onClick={() => close(true)}
              >
                {w('confirm')}
              </button>
            </>
          }
        >
          {open.body && <p className="deskAsk">{open.body}</p>}
        </DialogShell>
      </ServicesContext.Provider>,
      document.body,
    )
  return { ask, dialog }
}
