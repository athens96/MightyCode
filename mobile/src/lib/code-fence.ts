import { sourceLanguage, type SourceLanguage } from '@/lib/highlight';

/** A fence's word (` ```ts `) → the highlighter's language, for the names replies actually use. */
const ALIASES: Readonly<Record<string, SourceLanguage>> = {
  ts: 'javascript',
  tsx: 'javascript',
  typescript: 'javascript',
  js: 'javascript',
  jsx: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  py: 'python',
  rs: 'rust',
  sh: 'shell',
  bash: 'shell',
  zsh: 'shell',
  console: 'shell',
  shellscript: 'shell',
  yml: 'yaml',
  kt: 'kotlin',
  kts: 'kotlin',
  cpp: 'c',
  'c++': 'c',
  h: 'c',
  hpp: 'c',
  objc: 'c',
  'objective-c': 'c',
  cs: 'c',
  csharp: 'c',
  jsonc: 'json',
  json5: 'json',
  svg: 'xml',
  scss: 'css',
  less: 'css',
  make: 'makefile',
  docker: 'dockerfile',
  golang: 'go',
};

export interface FenceLanguage {
  /** The fence's own word, shown on the bar, or null when it named none. */
  label: string | null;
  /** The highlighter's language; `plain` draws the block uncoloured. */
  language: SourceLanguage;
}

/** A fence's info string (` ```ts title=x `) → the bar's word and the language to colour it in. */
export function fenceLanguage(info: string | null | undefined): FenceLanguage {
  const label = info?.split(/\s+/).find((word) => word.length > 0) ?? null;
  if (!label) return { label: null, language: 'plain' };
  const name = label.toLowerCase();
  // Own keys only: `constructor` or `__proto__` must not find Object's members and reach the highlighter.
  const alias = Object.prototype.hasOwnProperty.call(ALIASES, name) ? ALIASES[name] : undefined;
  return { label, language: alias ?? sourceLanguage(name) };
}

/** Past this a fence is drawn uncoloured: a streamed reply re-colours it on every chunk. */
export const MAX_FENCE_HIGHLIGHT = 40_000;
