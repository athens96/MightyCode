/** What a secret in a notification line becomes (the host's word for it too). */
export const REDACTED_SECRET = '[REDACTED_SECRET]';

const KEY_WORD = /^(password|passwd|pwd|passphrase|secret|token|api[_-]?key|apikey|access[_-]?key|private[_-]?key|client[_-]?secret|auth)$/i;
const SECRET_NAME = /(password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|credential|auth)/i;

const PATTERNS: RegExp[] = [
  // URL user info: scheme://user:password@host
  /([a-z][a-z0-9+.-]*:\/\/[^\s:/@]+:)[^\s@/]+(@)/gi,
  // Bearer / Basic tokens
  /\b(Bearer|Basic)\s+[A-Za-z0-9._~+/=-]{8,}/gi,
  // JWTs
  /\beyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}(\.[A-Za-z0-9_-]*)?/g,
  // Well-known key shapes
  /\b(sk|rk|pk)[-_](live|test|ant|proj)?[-_]?[A-Za-z0-9_-]{12,}/g,
  /\bgh[pousr]_[A-Za-z0-9]{20,}/g,
  /\bgithub_pat_[A-Za-z0-9_]{20,}/g,
  /\bxox[abpr]-[A-Za-z0-9-]{10,}/g,
  /\bAKIA[0-9A-Z]{16}\b/g,
  /\bAIza[0-9A-Za-z_-]{30,}/g,
  /-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(-----END [A-Z ]*PRIVATE KEY-----|$)/g,
];

/** A long word mixing upper case, lower case and digits (an AWS secret key, a random token). */
function looksRandom(word: string): boolean {
  const bare = word.replace(/^["'(\[]+|["'),.;\]]+$/g, '');
  if (bare.length < 32 || !/^[A-Za-z0-9/+=_-]+$/.test(bare)) return false;
  return /[A-Z]/.test(bare) && /[a-z]/.test(bare) && /[0-9]/.test(bare);
}

/**
 * Takes secrets out of a line a notification shows: URL passwords, tokens, keys, `NAME=value` where the name says secret,
 * `password: value`, and long random-looking words. The host does the same before it sends a label; this is for text the phone
 * reads from the host's live state itself.
 */
export function redactNotificationText(text: string): string {
  let out = text;
  for (const pattern of PATTERNS) {
    out = out.replace(pattern, (match: string, ...groups: unknown[]) => {
      if (pattern === PATTERNS[0]) return `${String(groups[0])}${REDACTED_SECRET}${String(groups[1])}`;
      if (pattern === PATTERNS[1]) return `${String(groups[0])} ${REDACTED_SECRET}`;
      return match.length > 0 ? REDACTED_SECRET : match;
    });
  }
  const words = out.split(/(\s+)/);
  let redactNext = false;
  for (let i = 0; i < words.length; i += 1) {
    const word = words[i] ?? '';
    if (word.trim() === '') continue;
    if (redactNext) {
      words[i] = REDACTED_SECRET;
      redactNext = false;
      continue;
    }
    const assignment = /^([A-Za-z_][A-Za-z0-9_.-]*)([:=])(.+)$/.exec(word);
    if (assignment && SECRET_NAME.test(assignment[1] ?? '') && assignment[3] !== REDACTED_SECRET) {
      words[i] = `${assignment[1]}${assignment[2]}${REDACTED_SECRET}`;
      continue;
    }
    const label = /^([A-Za-z_-]+)[:=]$/.exec(word);
    if (label && KEY_WORD.test(label[1] ?? '')) {
      redactNext = true;
      continue;
    }
    if (looksRandom(word)) words[i] = REDACTED_SECRET;
  }
  return words.join('');
}
