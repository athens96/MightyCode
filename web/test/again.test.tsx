// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, expect, test } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { content, sidebar } from '../src/Dashboard'
import { Desk } from '../src/desk'
import { w } from '../src/i18n'
import { Failure, type ConnectionEvents } from '../src/protocol'
import { Shell } from '../src/Shell'
import { mac, machines } from './render'

afterEach(cleanup)

/** A computer that ends the link once it is open, as it does when this browser's access changes there. */
async function ended(computers: typeof machines, problem: 'revoked' | 'denied' = 'revoked') {
  const links: ConnectionEvents[] = []
  const desk = new Desk(async (_, events) => {
    links.push(events)
    return { device: 'd', close() {}, request: async (_method, path) => (path === '/m1/info' ? fixture.info : fixture.state) }
  })
  await desk.select(mac)
  render(<Shell desk={desk} computers={computers} start={null} content={content} sidebar={sidebar} />)
  await screen.findByTestId('sidebar')
  act(() => links[0]!.closed(new Failure(problem)))
  expect(screen.getByRole('alert').textContent).toBe(w(problem))
  return links
}

test('a computer that ended the link is joined again with one press, in the same place (MC-537)', async () => {
  const links = await ended(machines)
  await userEvent.setup().click(screen.getByText(w('reconnect')))
  expect(await screen.findByTestId('sidebar')).toBeTruthy()
  expect(links).toHaveLength(2)
})

test('a one-time computer whose link ended, or one that said no, offers no way back', async () => {
  await ended(machines.filter((host) => host.serverId !== mac.serverId))
  expect(screen.queryByText(w('reconnect'))).toBeNull()
  cleanup()
  await ended(machines, 'denied')
  expect(screen.queryByText(w('reconnect'))).toBeNull()
})
