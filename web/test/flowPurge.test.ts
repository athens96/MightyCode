// MC-514: which desktop style rules the flow's sheet leaves out (flowBuild.mts flowPurge).
import { expect, test } from 'vitest'
import { flowPurge, namesClass, neededClasses } from '../flowBuild.mts'

test('a class counts as named as a word or by a prefix the code completes', () => {
  expect(namesClass("className={'sidebar-pane ' + x}", 'sidebar-pane')).toBe(true)
  expect(namesClass("const c = 'sidebar-' + kind", 'sidebar-pane-title')).toBe(true)
  expect(namesClass('const c = `split-${side}`', 'split-handle')).toBe(true)
  expect(namesClass("className='sidebar-panel'", 'sidebar-pane')).toBe(false)
  expect(namesClass("className='my-sidebar-pane'", 'sidebar-pane')).toBe(false)
})

test('a selector needs only the classes outside :not(), :is(), :where() and :has()', () => {
  expect(neededClasses('.a .b:hover > .c')).toEqual(['a', 'b', 'c'])
  expect(neededClasses('.a:not(.sidebar-x) .b:is(.c, :where(.d))')).toEqual(['a', 'b'])
})

test('only rules of the screens the flow never draws are left out', () => {
  const { dead } = flowPurge([new URL('../src/Flow.tsx', import.meta.url).pathname])
  expect(dead('.sidebar-tabs-track .sidebar-tab')).toBe(true)
  expect(dead('.dashboard-tile:hover')).toBe(true)
  expect(dead('.context-menu .menu-item')).toBe(true)
  // A class the flow draws, one outside those screens, and one behind :not() stay.
  expect(dead('.mighty-view')).toBe(false)
  expect(dead('.welcome')).toBe(false)
  expect(dead('.card:not(.sidebar-pane)')).toBe(false)
})
