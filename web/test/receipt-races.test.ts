import { afterEach, expect, test, vi } from 'vitest'
import { z } from 'zod'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { Desk } from '../src/desk'
import { computer, Failure } from '../src/protocol'

afterEach(() => vi.unstubAllGlobals())

test.each(['accepted', 'pending'])(
  'a second lost reply is checked once when the first lookup returns %s',
  async (state) => {
    const stored = new Map<string, string>()
    vi.stubGlobal('sessionStorage', {
      getItem: (key: string) => stored.get(key),
      setItem: (key: string, value: string) => stored.set(key, value),
      removeItem: (key: string) => stored.delete(key),
    })
    const first = Promise.withResolvers<unknown>()
    const posts: string[] = []
    const lookups: string[] = []
    const desk = new Desk(async () => ({
      close() {},
      async request(method, path, body) {
        if (path === '/m1/info') return fixture.info
        if (path === '/m1/state') return fixture.state
        if (method === 'POST') {
          posts.push(z.object({ actionId: z.uuidv4() }).parse(body).actionId)
          throw new Failure('timeout')
        }
        lookups.push(path)
        return lookups.length === 1 ? first.promise : { state: 'accepted', runId: 'run-2' }
      },
    }))
    await desk.select(computer.parse(fixture.computers[0]))
    const view = desk.snapshot()
    if (view.kind !== 'online') throw new Error('not online')
    const submit = (text: string) => desk.command(view, '/m1/sessions/s1/submit', { text })
    await expect(submit('one')).rejects.toMatchObject({ reason: 'unknown' })
    expect(lookups).toEqual(['/m1/requests/' + posts[0]])
    const checking = desk.reconcile()
    await expect(submit('two')).rejects.toMatchObject({ reason: 'unknown' })
    first.resolve({ state })
    await checking

    expect(posts).toHaveLength(2)
    expect(lookups).toEqual(posts.map((id) => '/m1/requests/' + id))
    const saved = [...stored.values()].flatMap((value) => JSON.parse(value))
    expect(saved).toEqual(state === 'pending' ? [{ actionId: posts[0], at: expect.any(Number) }] : [])
    expect(desk.snapshot()).toMatchObject({
      receipts: [
        { actionId: posts[0], state },
        { actionId: posts[1], state: 'accepted', runId: 'run-2' },
      ],
    })
  },
)
