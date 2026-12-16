export function randomBytes(length: number) {
  return crypto.getRandomValues(new Uint8Array(length))
}
