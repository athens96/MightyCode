// A build-time relay override must be a bare wss:// origin: the client appends /ws?… to it and the
// site's CSP connect-src lists it verbatim. Anything else fails the build instead of shipping a page
// that cannot connect or that connects somewhere unintended.
export function relayAddress(value: string | undefined) {
  if (value === undefined || value === '') return undefined
  let url: URL | undefined
  try {
    url = new URL(value)
  } catch {
    url = undefined
  }
  if (
    !url ||
    url.protocol !== 'wss:' ||
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    url.pathname !== '/' ||
    url.origin !== value
  )
    throw new Error('VITE_MIGHTY_RELAY must be a wss:// origin without a path, such as wss://relay.example.org')
  return value
}
