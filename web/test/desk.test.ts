import { expect, test } from 'vitest'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { Desk } from '../src/desk'
import { computer, Failure, type ConnectionEvents, type Pipe } from '../src/protocol'

const [mac, pc] = computer.array().length(2).parse(fixture.computers)
if (!mac || !pc) throw new Error('The two hosts fixture is missing')
test('same name, same IDs and A → B → A cannot revive an earlier connection', async () => {
  let count = 0
  const events: ConnectionEvents[] = []
  const old = Promise.withResolvers<unknown>()
  const closed: number[] = []
  const desk = new Desk(async (_, listener) => {
    events.push(listener)
    const index = count++
    return {
      request: async (_, path) =>
        path.endsWith('info') ? fixture.info : index === 0 ? old.promise : { ...fixture.state, revision: 4 + index },
      close: () => {
        closed.push(index)
      },
    }
  })
  const first = desk.select(mac)
  await new Promise((resolve) => setTimeout(resolve, 0))
  await desk.select(pc)
  expect(desk.snapshot()).toMatchObject({ kind: 'online', host: { platform: 'win32' }, data: { revision: 5 } })
  await desk.select(mac)
  old.resolve(fixture.state)
  events[0]?.closed(new Failure('revoked'))
  events[1]?.pending()
  await first
  expect(desk.snapshot()).toMatchObject({ kind: 'online', host: { platform: 'darwin' }, data: { revision: 6 } })
  expect(closed).toEqual([0, 1])
})
test('loading, awaiting approval, empty and lost access are distinct states', async () => {
  const connect = Promise.withResolvers<Pipe>()
  const views: string[] = []
  const desk = new Desk(async (_, listener) => {
    listener.pending()
    return connect.promise
  })
  desk.subscribe(() => views.push(desk.snapshot().kind))
  const selected = desk.select(mac)
  connect.resolve({ request: async (_, path) => (path.endsWith('info') ? fixture.info : fixture.empty), close() {} })
  await selected
  expect(views.slice(-3)).toEqual(['loading', 'pending', 'online'])
  expect(desk.snapshot()).toMatchObject({ data: { workspaces: [], sessions: [] } })
  for (const problem of ['revoked', 'offline', 'unsupported'] as const) {
    const failing = new Desk(async () => {
      throw new Failure(problem)
    })
    await failing.select(pc)
    // A first connection that failed is not tried again by itself.
    expect(failing.snapshot()).toMatchObject({ kind: 'error', problem, reconnect: false })
    expect(failing.snapshot()).not.toHaveProperty('data')
  }
})
test('older hosts never get a state request', async () => {
  const paths: string[] = []
  const desk = new Desk(async () => ({
    request: async (_, path) => {
      paths.push(path)
      return { protocol: 1 }
    },
    close() {},
  }))
  await desk.select(mac)
  expect(desk.snapshot()).toMatchObject({ kind: 'error', problem: 'unsupported' })
  expect(paths).toEqual(['/m1/info'])
})
