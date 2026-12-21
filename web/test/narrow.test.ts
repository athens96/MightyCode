// MC-514: the build's narrower modules (narrow.mts) behave as the ones they replace.
import { readFileSync } from 'node:fs'
import { x25519 as noble } from '@noble/curves/ed25519'
import { expect, test } from 'vitest'
import { z } from 'zod'
import { fromBase64 as relayFromBase64, toBase64Url as relayToBase64Url } from '../../mobile/src/api/relay/crypto'
import { lucide } from '../../native/windows/web/src/icons/lucide'
import { webIconNames } from '../narrow.mts'
import { fromBase64, toBase64Url } from '../src/identity'
import { x25519 } from '../src/narrow/x25519'
// @ts-expect-error -- zod's own JavaScript, as the build uses it
import * as narrow from '../src/narrow/zodJsonSchema.js'
import * as real from '../node_modules/zod/v4/core/json-schema-processors.js'

const hex = (text: string) => Uint8Array.from(text.match(/../g)!, (byte) => parseInt(byte, 16))

test('X25519 alone answers RFC 7748 and as the whole curve package does', () => {
  // RFC 7748 6.1.
  const alice = hex('77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a')
  const bob = hex('5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb')
  expect(x25519.getPublicKey(alice)).toEqual(hex('8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a'))
  expect(x25519.getSharedSecret(alice, x25519.getPublicKey(bob))).toEqual(
    hex('4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742'),
  )
  for (let i = 0; i < 20; i++) {
    const [a, b] = [crypto.getRandomValues(new Uint8Array(32)), crypto.getRandomValues(new Uint8Array(32))]
    expect(x25519.getPublicKey(a)).toEqual(noble.getPublicKey(a))
    expect(x25519.getSharedSecret(a, noble.getPublicKey(b))).toEqual(noble.getSharedSecret(a, noble.getPublicKey(b)))
  }
})

test('the first page base64 writes and reads keys as the relay crypto does', () => {
  for (const size of [0, 1, 2, 3, 32, 64, 71, 72]) {
    const bytes = crypto.getRandomValues(new Uint8Array(size))
    expect(toBase64Url(bytes)).toBe(relayToBase64Url(bytes))
    const key = Buffer.from(bytes).toString('base64')
    expect(fromBase64(key)).toEqual(relayFromBase64(key))
  }
})

test('zod tells its bounds as before without its JSON Schema output (the build swaps it in; tests load zod as it ships)', () => {
  const schemas = [
    z.string().min(2).max(5),
    z.number().int().gt(0).lte(9).multipleOf(3),
    z.uuidv4(),
    z.string().regex(/^a/).length(4),
    z.bigint().positive(),
    z.array(z.string()).min(1),
    z.base64(),
  ]
  for (const schema of schemas) expect(narrow.aggregateChecks(schema)).toEqual(real.aggregateChecks(schema))
  expect(() => narrow.createToJSONSchemaMethod()()).toThrow(/not part of the web build/)
  expect(() => narrow.stringProcessor()).toThrow(/not part of the web build/)
  // Every processor zod's schemas name is there.
  const names = readFileSync(new URL('../node_modules/zod/v4/classic/schemas.js', import.meta.url), 'utf8').matchAll(/processors\.(\w+)\(/g)
  for (const [, name] of names) expect(narrow).toHaveProperty(name!)
})

test('the web screens keep every icon they name, and the flow keeps the whole set', () => {
  const names = webIconNames(Object.keys(lucide))
  for (const name of ['folder', 'panel-left', 'monitor-x', 'hourglass', 'share-2', 'message-square', 'loader-circle', 'triangle-alert'])
    expect(names).toContain(name)
  expect(names.length).toBeLessThan(Object.keys(lucide).length)
})
