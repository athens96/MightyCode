import { expect, test } from 'vitest'
import fixture from '../../native/contracts/fixtures/link-pictures.json'
import { codePattern, formatCode, normalizeCode, pictures } from '../src/linking'

test('the pictures of a fingerprint match every shared vector the app is checked against (MC-510)', () => {
  expect(fixture.pictures).toHaveLength(64)
  expect(new Set(fixture.pictures).size).toBe(64)
  expect(fixture.vectors.length).toBeGreaterThan(0)
  for (const vector of fixture.vectors) {
    const shown = pictures(vector.fingerprint)
    expect(shown).toHaveLength(6)
    expect(shown.join('')).toBe(vector.pictures)
  }
  // The first 36 bits pick them: the rest of the fingerprint does not matter.
  const [first] = fixture.vectors
  expect(pictures(first!.fingerprint.slice(0, 7) + 'A'.repeat(36))).toEqual(pictures(first!.fingerprint))
  expect(() => pictures('not base64url!')).toThrow()
  expect(() => pictures('AAAA')).toThrow()
})

test('a typed or pasted code is read in its canonical form, either the short or the older format', () => {
  expect(normalizeCode('04hm-asw9')).toBe('04HMASW9')
  expect(normalizeCode(' 04HM ASW9\n')).toBe('04HMASW9')
  // Crockford: O reads as zero, I and L as one.
  expect(normalizeCode('o4hm-aswl')).toBe('04HMASW1')
  expect(normalizeCode('i1L0-oOOO')).toBe('11100000')
  expect(normalizeCode('12ab-3456-cdef')).toBe('12AB3456CDEF')
  for (const code of ['04HMASW9', 'ZZZZZZZZ', '12AB3456CDEF']) expect(codePattern.test(code)).toBe(true)
  for (const code of ['04HMASW', '04HMASWU', '04HM-ASW9', '12AB3456CDEG', '04hmasw9', '04HMASW99'])
    expect(codePattern.test(code)).toBe(false)
  expect(formatCode('04HMASW9')).toBe('04HM-ASW9')
  expect(formatCode('12AB3456CDEF')).toBe('12AB-3456-CDEF')
  expect(formatCode('04H')).toBe('04H')
  expect(formatCode('')).toBe('')
})
