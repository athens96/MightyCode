import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Desk } from '../src/desk'
import { Shell } from '../src/Shell'
import { content, sidebar } from '../src/Dashboard'
import { computer, type Computer, type Pipe } from '../src/protocol'
import { deskWords } from '../src/deskWords'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
export const machines = computer.array().parse(fixture.computers)
export const mac = computer.parse(fixture.computers[0])
export const pc = computer.parse(fixture.computers[1])
type Receive = (host: Computer, ...args: Parameters<Pipe['request']>) => unknown
export async function openDesk(receive: Receive, access = fixture.info.access, capabilities = fixture.info.capabilities) {
  const desk = new Desk(async (host) => ({
    device: 'test-device',
    close() {},
    async request(method, path, body) {
      if (path === '/m1/info') return { ...fixture.info, access, capabilities }
      return receive(host, method, path, body)
    },
  }))
  await desk.select(mac)
  const rendered = render(<Shell desk={desk} computers={machines} start={null} content={content} sidebar={sidebar} />)
  // The sidebar's code and words come in files of their own.
  await screen.findByTestId('sidebar')
  return { desk, user: userEvent.setup(), ...rendered }
}

/** The desktop's words for its own controls (the sidebar, the input box). */
export { deskWords }
/** The input box's round button: send, queue or stop, whichever it is now. */
export const primary = () => screen.getByTestId<HTMLButtonElement>('composer-primary')
export const editor = () => screen.findByTestId<HTMLTextAreaElement>('composer-input')
const list = () => document.querySelector<HTMLElement>('.listing')!
/** A request in the inbox's own list, not the pane of the same name in the sidebar. */
export const inboxRow = (title: string) => within(list()).findByText(title)
/** The Stop beside the round button, or the round button itself while the box is empty. */
export const stop = () =>
  screen.getByRole<HTMLButtonElement>('button', { name: deskWords('composer.stop.name') })
