// @vitest-environment jsdom
import { afterEach, expect, test } from 'vitest'
import { act, cleanup, fireEvent, screen } from '@testing-library/react'
import fixture from '../../native/contracts/fixtures/web-0.9.json'
import { w } from '../src/i18n'
import { openDesk } from './render'

afterEach(cleanup)

async function windows() {
  const posts: string[] = []
  const session = fixture.state.sessions[0]!
  let sessions = fixture.state.sessions
  const workspaces = [...fixture.state.workspaces, { id: 'w2', name: 'Pluto' }]
  const opened = await openDesk((_, method, path) => {
    if (method === 'POST') {
      posts.push(path)
      return { accepted: 'queued' }
    }
    if (path === '/m1/state') return { ...fixture.state, workspaces, sessions }
    if (path === '/m1/bots') return { timeZone: 'UTC', paused: false, approvals: [], reports: [], bots: [] }
    if (path === '/m1/loops') return { enabled: true, loops: [] }
    const current = sessions.find((item) => path === '/m1/sessions/' + item.id)
    if (current)
      return { protocol: 1, revision: current.revision, session: current, entries: [], permissions: [], queued: [] }
    throw Error('Unexpected read')
  })
  function remove() {
    sessions = sessions.filter((s) => s.id !== session.id)
  }
  return { ...opened, posts, remove }
}

test('opening a window moves focus into its detail and Back returns to the selected row', async () => {
  const { user, desk } = await windows()
  const row = screen.getByRole('button', { name: /Review/ })
  row.focus()
  await user.keyboard('{Enter}')
  const composer = await screen.findByRole('textbox')
  expect(document.activeElement).toBe(screen.getByRole('region', { name: /Review/ }))
  await user.tab()
  const back = screen.getByRole('button', { name: w('goBack') })
  expect(document.activeElement).toBe(back)
  await user.type(composer, 'keep focus here')
  await act(() => desk.refresh(false))
  expect(document.activeElement).toBe(composer)
  await user.click(back)
  expect(document.activeElement).toBe(row)
})

test('Back lands on search if the original window disappeared', async () => {
  const { user, desk, remove } = await windows()
  await user.click(screen.getByText('Review'))
  await screen.findByRole('textbox')
  remove()
  await act(() => desk.refresh(false))
  await user.click(screen.getByRole('button', { name: w('goBack') }))
  expect(document.activeElement).toBe(screen.getByRole('searchbox'))
})

test('Back can find the matching window even when the conversation was opened from a result', async () => {
  const { user } = await windows()
  await user.click(screen.getByText(w('inbox')))
  await user.click(await screen.findByText('Build'))
  await screen.findByRole('textbox')
  const back = screen.getByRole('button', { name: w('goBack') })
  back.focus()
  await user.keyboard('{Enter}')
  expect(document.activeElement).toBe(screen.getByRole('button', { name: /Build/ }))
})

test('each New window button names its workspace and gets focus back after cancelling', async () => {
  const { user } = await windows()
  const create = screen.getByRole('button', { name: /Pluto/ })
  expect(create.textContent).toContain(w('newWindow'))
  await user.click(create)
  expect(document.activeElement).toBe(screen.getByRole('region', { name: /Pluto/ }))
  await user.click(screen.getByRole('button', { name: w('cancel') }))
  expect(document.activeElement).toBe(create)
})

test('a stop confirmation focuses Cancel and Escape returns to Stop without sending the draft', async () => {
  const { user, posts } = await windows()
  await user.click(screen.getByText('Review'))
  const composer = await screen.findByRole('textbox')
  await user.type(composer, 'unfinished task')
  const stop = () => screen.getByRole('button', { name: w('stop') })
  stop().focus()
  await user.keyboard('{Enter}')
  expect(document.activeElement).toBe(screen.getByRole('button', { name: w('cancel') }))
  fireEvent.keyDown(composer, { key: 'Escape', isComposing: true })
  expect(screen.getByText(w('stopHelp'))).toBeTruthy()
  await user.tab()
  expect(document.activeElement).toBe(screen.getByRole('button', { name: w('confirm') }))
  await user.keyboard('{Escape}')
  expect(screen.queryByText(w('stopHelp'))).toBeNull()
  expect(document.activeElement).toBe(stop())
  expect(composer).toHaveProperty('value', 'unfinished task')
  expect(posts).toEqual([])
})

test('pressing Enter after clicking Cancel cannot send an unfinished task', async () => {
  const { user, posts } = await windows()
  await user.click(screen.getByText('Review'))
  const composer = await screen.findByRole('textbox')
  await user.type(composer, 'unfinished task')
  await user.click(screen.getByText(w('stop')))
  await user.click(screen.getByText(w('cancel')))
  await user.keyboard('{Enter}')
  expect(posts).toEqual([])
  expect(composer).toHaveProperty('value', 'unfinished task')
  expect(document.activeElement).toBe(screen.getByRole('button', { name: w('cancel') }))
})
