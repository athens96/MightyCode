// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest'
import { updates } from '../src/update'

const answer = (build?: string, status = 200) =>
  new Response(null, { status, headers: build === undefined ? {} : { 'X-Mighty-Build': build } })

function visibility(state: DocumentVisibilityState) {
  Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => state })
}

afterEach(() => {
  visibility('visible')
  vi.useRealTimers()
})

// MC-508: a deployed build other than the page's own is announced once; the same build, a bad header or a failed answer is not.
test('a different deployed build is found; the same one, a malformed one or a failure is not', async () => {
  let served: Response | Error = answer('aaa111')
  const ask = vi.fn(async () => {
    if (served instanceof Error) throw served
    return served
  })
  const seen = vi.fn()
  const page = updates('aaa111', ask)
  page.subscribe(seen)
  await page.check()
  expect(page.latest()).toBeUndefined()
  for (const bad of [answer('../etc'), answer(), answer('bbb222', 503), new Error('offline')]) {
    served = bad
    await page.check()
    expect(page.latest()).toBeUndefined()
  }
  served = answer('bbb222')
  await page.check()
  await page.check()
  expect(page.latest()).toBe('bbb222')
  expect(seen).toHaveBeenCalledTimes(1)
})

test('a local build without an ID never asks the server', async () => {
  const ask = vi.fn(async () => answer('bbb222'))
  const page = updates('', ask)
  await page.check()
  const stop = page.watch()
  stop()
  expect(ask).not.toHaveBeenCalled()
  expect(page.latest()).toBeUndefined()
})

// The page reloads by itself only while hidden and only when the shell says nothing would be lost.
test('a hidden tab with nothing to lose reloads; a visible one or one with work waits for the button', async () => {
  const reload = vi.fn()
  let safe = false
  const page = updates('aaa111', async () => answer('bbb222'), () => safe, reload)
  visibility('hidden')
  await page.check()
  expect(page.latest()).toBe('bbb222')
  expect(reload).not.toHaveBeenCalled()
  safe = true
  visibility('visible')
  await page.check()
  expect(reload).not.toHaveBeenCalled()
  visibility('hidden')
  await page.check()
  expect(reload).toHaveBeenCalledTimes(1)
})

test('watching checks at once, when the tab returns, and stops cleanly', async () => {
  vi.useFakeTimers()
  const ask = vi.fn(async () => answer('aaa111'))
  const page = updates('aaa111', ask)
  const stop = page.watch()
  await vi.waitFor(() => expect(ask).toHaveBeenCalledTimes(1))
  document.dispatchEvent(new Event('visibilitychange'))
  await vi.waitFor(() => expect(ask).toHaveBeenCalledTimes(2))
  await vi.advanceTimersByTimeAsync(5 * 60_000)
  expect(ask).toHaveBeenCalledTimes(3)
  stop()
  await vi.advanceTimersByTimeAsync(10 * 60_000)
  document.dispatchEvent(new Event('visibilitychange'))
  expect(ask).toHaveBeenCalledTimes(3)
})
