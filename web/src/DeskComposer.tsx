// MC-524: the desktop's own input box (native/windows/web/src/composer/Composer.tsx) for the pane shown. The draft, its lock while a
// reply is out or lost, and what may be sent stay the page's (ui.tsx `useDraft`); the box draws them and its calls are answered here.
import '../../native/windows/web/src/composer/composer.css'
import '../../native/windows/web/src/composer/toolbar.css'
import { useEffect, useLayoutEffect, useMemo, useRef } from 'react'
import type { Offers } from '../../native/windows/web/src/app/offers'
import type { PushMessage } from '../../native/windows/web/src/bridge/protocol'
import { Composer } from '../../native/windows/web/src/composer/Composer'
import type { SendResult } from '../../native/windows/web/src/composer/types'
import type { AppSnapshot } from '../../native/windows/web/src/store/models'
import { composerSession, composerState, lockedSettings, settingRows, type SettingChange } from './deskMap'
import type { Args } from './deskPage'
import { deskWords } from './deskWords'
import { DeskBox, useAsk, useDeskServices, useDeskStore, useSend } from './DeskScreen'
import { w } from './i18n'
import { Failure, label } from './protocol'
import { stopped, submitted, type Detail } from './sessions'
import { barred, bytes, useDraft, useNow, type Screen } from './ui'

/** What a request carries at most (the computer refuses more). */
const maximum = 32768

type Props = { screen: Screen; data: Detail; path: string; shown: boolean }
export function DeskComposer({ screen, data, path, shown }: Props) {
  const { view, desk } = screen
  const { access } = view.info
  // MC-546: without a link the words can be written on, and nothing can be sent, stopped or changed.
  const away = view.kind === 'stored'
  const could = away ? view.was : access
  const { session, settings } = data
  const draft = useDraft(screen, path + '/submit')
  const task = useSend(false)
  const now = useNow(view)
  const box = useRef<HTMLDivElement>(null)
  const { text } = draft
  const large = bytes(text) > maximum
  const free = !draft.waiting && !task.busy && !large
  const writing = { text, free: free && !away, stopping: task.busy || away }
  const mayChange = access.execute && access.settings === true && !!settings
  const locked = lockedSettings(settings, session)

  const messages = useMemo(
    (): PushMessage[] => [
      {
        kind: 'snapshot',
        snapshot: {
          version: 1,
          workspaces: [],
          sessions: [composerSession(data, '')],
          activeSessionId: session.id,
          crossWorkspaceLookup: false,
          voiceEnabled: false,
        } as unknown as AppSnapshot,
      },
      { kind: 'composer', state: composerState(data, writing) },
    ],
    [data, text, writing.free, writing.stopping],
  )
  const store = useDeskStore(messages)

  // The words the editor holds. The page's draft changes without it when a lost reply settles, a request is taken, or on a form that was left.
  const held = useRef(text)
  const mounted = useRef(true)
  useLayoutEffect(() => {
    mounted.current = true
    return () => {
      mounted.current = false
    }
  }, [])
  useEffect(() => {
    if (held.current === text) return
    held.current = text
    store.dispatch({ kind: 'fill', paneId: session.id, text, quiet: true })
  }, [store, session.id, text])
  const write = (words: string) => {
    if (words === held.current) return
    held.current = words
    task.clear()
    draft.edit(words)
  }

  async function submit(words: string): Promise<SendResult> {
    const kept = (outcome: SendResult['outcome'], left: string): SendResult => ({
      outcome,
      draft: left,
      state: composerState(data, { ...writing, text: left }),
    })
    if (!words.trim()) return kept('none', words)
    // Send is disabled while sending; focus waits in the text, which only reads until the computer answers (MC-515).
    box.current?.querySelector('textarea')?.focus()
    write(words)
    let outcome: 'queued' | 'started' | undefined
    await task.send(async () => {
      const reply = await draft.send(() => desk.command(view, path + '/submit', { text: words }))
      // Another form has this draft's request on its way.
      if (reply === undefined) return
      outcome = submitted.parse(reply).accepted === 'queued' ? 'queued' : 'started'
      // Emptied through the page's draft (above), so a box drawn again meanwhile is emptied too.
      draft.edit('')
      return outcome === 'queued' ? 'taskQueued' : 'taskAccepted'
    })
    // Nothing went: the words stay in the box.
    if (!outcome) throw new Error(w('failed'))
    return kept(outcome, '')
  }
  async function change(input: SettingChange) {
    let moved = false
    try {
      await task.send(async () => {
        try {
          await desk.command(view, path + '/settings', input)
        } catch (error) {
          // The pane started working (or changed on the desktop) before this view caught up: say so, not "gone".
          moved = error instanceof Failure && error.status === 409
          throw error
        }
        return 'settingsChanged'
      })
    } catch (error) {
      throw moved ? new Error(w('settingsWhileRunning')) : error
    }
  }
  async function stop() {
    if (!(await ask({ title: w('stopHelp'), danger: true, method: 'stop', id: session.id }))) return
    await task.send(async () => {
      if (!stopped.parse(await desk.command(now(), path + '/stop', {})).stopped) throw new Failure('gone')
      return 'taskStopped'
    })
  }
  // What the rows of the open menu ask for: a live update may add or drop rows under it, so a row is not looked up again by its place.
  const opened = useRef<(SettingChange | undefined)[]>([])
  const menu = (name: string) => settingRows(data, name, mayChange, deskWords('composer.effort.label'))
  const open = (name: string) => {
    const { rows, asks } = menu(name)
    opened.current = asks
    return rows
  }
  const answer = (method: string, args: Args): unknown => {
    switch (method) {
      case 'composerState':
        return composerState(data, writing)
      case 'updateDraft':
        // A box that closed, or whose request is out, has nothing newer than the page.
        return mounted.current && !draft.waiting ? write(String(args.text)) : undefined
      case 'send':
        return submit(String(args.text))
      case 'stop':
        return stop()
      case 'composerMenu':
        return open(String(args.menu))
      case 'composerMenuChoose': {
        const input = opened.current[(args.path as number[])[0] ?? -1]
        return input && change(input)
      }
      default:
        throw new Error(w('denied'))
    }
  }
  const services = useDeskServices(store, answer)
  const offers: Offers = {
    has: (method) => {
      if (method === 'send' || method === 'stop') return could.execute
      return method === 'composerMenu' || method === 'updateDraft'
    },
    off: (method, id) => {
      if (method === 'send') return !writing.free
      if (method === 'stop') return away || session.status !== 'running'
      if (method === 'updateDraft') return draft.waiting || task.busy
      // The narrow box's one menu opens to be read; its rows are off instead.
      return method === 'composerMenu' && (task.busy || (id !== 'options' && (!mayChange || !!locked)))
    },
  }
  const { ask, dialog } = useAsk(services, offers, label(view.host), task.busy, () => box.current?.querySelector('textarea') ?? null)

  if (!shown) return null
  return (
    <>
      <DeskBox services={services} offers={offers}>
        {/* Each change is kept at once: the box itself reports one only after typing rests. */}
        <div
          ref={box}
          className="deskComposer"
          onInput={(event) => {
            const from = event.target
            if (from instanceof HTMLTextAreaElement && from.dataset.testid === 'composer-input' && !from.readOnly) write(from.value)
          }}
        >
          {!access.execute && <div className="composer-row">{barred(view)}</div>}
          {large && (
            <div className="composer-row composer-error" role="alert">
              {w('tooLong')}
            </div>
          )}
          {draft.notice && <div className="composer-row">{draft.notice}</div>}
          <div className="deskQuiet">{task.notice}</div>
          <Composer key={session.id} session={composerSession(data, text)} />
        </div>
      </DeskBox>
      {dialog}
    </>
  )
}
