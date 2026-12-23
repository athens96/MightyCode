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
