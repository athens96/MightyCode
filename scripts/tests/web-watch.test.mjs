import assert from 'node:assert/strict'
import test from 'node:test'
import { keepWatch, problems, watch } from '../web/watch.mjs'

const day = 86_400_000
const now = Date.parse('2026-12-23T00:00:00Z')
const well = { health: { ok: true, backup: 'ok' }, build: '17e3797d2670', certificateEnds: now + 60 * day, now }

test('a healthy service, with or without the backup field, has no problem', () => {
  assert.deepEqual(problems(well), [])
  assert.deepEqual(problems({ ...well, health: { ok: true } }), [])
})

test('each thing a person must act on is named', () => {
  const one = (change, words) => {
    const found = problems({ ...well, ...change })
    assert.equal(found.length, 1)
    assert.match(found[0], words)
  }
  one({ health: { ok: false } }, /healthz/)
  one({ health: null }, /healthz/)
  one({ health: { ok: true, backup: 'late' } }, /older than a day/)
  one({ health: { ok: true, backup: 'none' } }, /no account backup/)
  one({ build: null }, /build/)
  one({ certificateEnds: now + 13 * day }, /13 days/)
  one({ certificateEnds: NaN }, /certificate/)
})

test('one lost request is not an outage, three are', async () => {
  let looks = 0
  let waits = 0
  const wait = async () => void waits++
  const flaky = async () => {
    if (++looks < 3) throw new Error('reset')
    return well
  }
  assert.deepEqual((await watch('https://web.example.org', { see: flaky, wait })).found, [])
  assert.deepEqual([looks, waits], [3, 2])
  const down = async () => {
    throw new Error('refused')
  }
  assert.match((await watch('https://web.example.org', { see: down, wait })).found[0], /refused/)
})

test('a long watch looks every ten minutes and ends at its time', async () => {
  let time = 0
  const at = []
  const see = async () => (at.push(time / 60_000), well)
  const wait = async (ms) => void (time += ms)
  const { found } = await keepWatch('https://web.example.org', 30, { see, wait, clock: () => time })
  assert.deepEqual(found, [])
  assert.deepEqual(at, [0, 10, 20, 30])
  at.length = 0
  await keepWatch('https://web.example.org', 0, { see, wait, clock: () => time })
  assert.equal(at.length, 1)
})

test('a long watch ends at the first outage, so the alert does not wait for its end', async () => {
  let time = 0
  const wait = async (ms) => void (time += ms)
  const see = async () => {
    if (time >= 10 * 60_000) throw new Error('refused')
    return well
  }
  const { found } = await keepWatch('https://web.example.org', 340, { see, wait, clock: () => time })
  assert.match(found[0], /refused/)
  assert.equal(time, 12 * 60_000)
})
