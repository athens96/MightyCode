import fixture from '../../native/contracts/fixtures/link-pictures.json'

const base64url = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_'

/**
 * The 6 pictures the app and the web show for a computer's key fingerprint (MC-510): the first 5 bytes of the
 * base64url fingerprint as a 40-bit big-endian value v, and picture i is `pictures[(v >> (34 - 6i)) & 63]`.
 * The Rust app and this module test against the same vectors in native/contracts/fixtures/link-pictures.json.
 */
export function pictures(fingerprint: string): string[] {
  // 7 characters carry 42 bits; the first 40 are the 5 bytes.
  let bits = 0n
  for (const char of fingerprint.slice(0, 7)) {
    const value = base64url.indexOf(char)
    if (value < 0) throw new Error('Not a base64url fingerprint')
    bits = (bits << 6n) | BigInt(value)
  }
  if (fingerprint.length < 7) throw new Error('Not a base64url fingerprint')
  const v = bits >> 2n
  return Array.from({ length: 6 }, (_, i) => fixture.pictures[Number((v >> BigInt(34 - 6 * i)) & 63n)] ?? '')
}

/** Upper case without dashes or spaces; Crockford's O reads as 0 and I and L as 1. */
export function normalizeCode(text: string) {
  return text
    .toUpperCase()
    .replace(/[\s-]/g, '')
    .replace(/O/g, '0')
    .replace(/[IL]/g, '1')
}
/** An 8-character Crockford base32 code (MC-510), or the 12 hex digits an app before it shows. */
export const codePattern = /^(?:[0-9A-F]{12}|[0-9A-HJKMNP-TV-Z]{8})$/
/** The code as people read it: groups of 4 with dashes, `XXXX-XXXX`. */
export function formatCode(code: string) {
  return (code.match(/.{1,4}/g) ?? []).join('-')
}
