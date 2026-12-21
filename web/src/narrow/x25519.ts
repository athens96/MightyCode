// X25519 alone, built as @noble/curves 1.9.7's ed25519.js builds it (MIT, Paul Miller), without the Edwards curve, Ed25519 and
// SHA-512 that module also brings. The web build gives this to the relay crypto in place of `@noble/curves/ed25519` (MC-514);
// test/x25519.test.ts holds it to the package's own and to RFC 7748.
import { mod, pow2 } from '@noble/curves/abstract/modular.js'
import { montgomery } from '@noble/curves/abstract/montgomery.js'

const P = BigInt('0x7fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffed')

function pow_2_252_3(x: bigint) {
  const x2 = (x * x) % P
  const b2 = (x2 * x) % P
  const b4 = (pow2(b2, 2n, P) * b2) % P
  const b5 = (pow2(b4, 1n, P) * x) % P
  const b10 = (pow2(b5, 5n, P) * b5) % P
  const b20 = (pow2(b10, 10n, P) * b10) % P
  const b40 = (pow2(b20, 20n, P) * b20) % P
  const b80 = (pow2(b40, 40n, P) * b40) % P
  const b160 = (pow2(b80, 80n, P) * b80) % P
  const b240 = (pow2(b160, 80n, P) * b80) % P
  const b250 = (pow2(b240, 10n, P) * b10) % P
  return { pow_p_5_8: (pow2(b250, 2n, P) * x) % P, b2 }
}

function adjustScalarBytes(bytes: Uint8Array) {
  bytes[0]! &= 248
  bytes[31]! &= 127
  bytes[31]! |= 64
  return bytes
}

export const x25519 = montgomery({
  P,
  type: 'x25519',
  powPminus2: (x) => {
    const { pow_p_5_8, b2 } = pow_2_252_3(x)
    return mod(pow2(pow_p_5_8, 3n, P) * b2, P)
  },
  adjustScalarBytes,
})
