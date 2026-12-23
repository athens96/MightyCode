import { Component, lazy, Suspense, type ReactNode } from 'react'
import { w } from './i18n'
import { Inbox } from './Inbox'
import { Workspaces } from './Workspaces'
import { Empty, Loading, type Screen } from './ui'

// The desktop's loop and bot screens and their words, loaded when one of them first opens.
const withWords = async <T,>(file: Promise<T>) =>
  (await Promise.all([file, import('./deskWords').then((words) => words.loadDeskWords())]))[0]
const Loops = lazy(() => withWords(import('./Loops')).then((file) => ({ default: file.Loops })))
const Bots = lazy(() => withWords(import('./Bots')).then((file) => ({ default: file.Bots })))
const DeskSidebar = lazy(() => withWords(import('./DeskSidebar')).then((file) => ({ default: file.DeskSidebar })))

/** A section whose file cannot be fetched (an update replaced it, or the network dropped) or that fails; the menu stays. */
class Section extends Component<{ children: ReactNode }, { failed: boolean }> {
  override state = { failed: false }
  static getDerivedStateFromError() {
    return { failed: true }
  }
  override render() {
    if (!this.state.failed) return <Suspense fallback={<Loading />}>{this.props.children}</Suspense>
    return (
      <Empty icon="triangle-alert" title={w('screenUnavailable')}>
        <button onClick={() => location.reload()}>{w('tryAgain')}</button>
      </Empty>
    )
  }
}

export const sidebar = (screen: Screen) => (
  <Section>
    <DeskSidebar screen={screen} />
  </Section>
)

export function content(screen: Screen) {
  switch (screen.route.section) {
    case 'loops':
      return (
        <Section key="loops">
          <Loops screen={screen} />
        </Section>
      )
    case 'bots':
      return (
        <Section key="bots">
          <Bots screen={screen} />
        </Section>
      )
    case 'workspaces':
      return <Workspaces screen={screen} />
    case 'inbox':
      return <Inbox screen={screen} />
  }
}
