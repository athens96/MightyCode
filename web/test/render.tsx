import { render } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Desk } from '../src/desk'
import { Shell } from '../src/Shell'
import { content } from '../src/Dashboard'
import { computer, type Computer, type Pipe } from '../src/protocol'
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
  const rendered = render(<Shell desk={desk} computers={machines} start={null} content={content} />)
  return { desk, user: userEvent.setup(), ...rendered }
}
