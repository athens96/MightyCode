import { expect, test } from 'vitest'
import { relayAddress } from '../relay-address.mts'
import { relay } from '../src/protocol'

test('the default relay stays the public one unless a build names another', () => {
  expect(relay).toBe('wss://mighty-relay.athens96.workers.dev')
  expect(relayAddress(undefined)).toBeUndefined()
  expect(relayAddress('')).toBeUndefined()
})

test('a relay override must be a bare wss:// origin', () => {
  expect(relayAddress('wss://relay.example.org')).toBe('wss://relay.example.org')
  expect(relayAddress('wss://relay.example.org:8443')).toBe('wss://relay.example.org:8443')
  for (const bad of [
    'ws://relay.example.org',
    'https://relay.example.org',
    'wss://relay.example.org/',
    'wss://relay.example.org/ws',
    'wss://relay.example.org?x=1',
    'wss://user:pass@relay.example.org',
    'relay.example.org',
    'wss://RELAY.example.org',
  ])
    expect(() => relayAddress(bad), bad).toThrow('VITE_MIGHTY_RELAY')
})
