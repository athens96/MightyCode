import { BUNDLED_SHIKI_LANGUAGES } from '../panes/files/shikiLanguages';

/** The theme a reply's code block is coloured with: the file pane's dark Pierre theme, on the always-dark editor surface. */
export const CODE_THEME = 'pierre-dark';

/** Past these a block stays plain: colouring it on every streamed chunk would cost more than it shows. */
export const MAX_HIGHLIGHT_CHARS = 40_000;
export const MAX_HIGHLIGHT_LINES = 1_500;

const canonical: ReadonlyMap<string, string> = new Map(
  BUNDLED_SHIKI_LANGUAGES.flatMap((entry) => [entry.id, ...(entry.aliases ?? [])].map((name) => [name.toLowerCase(), entry.id] as const)),
);

export interface FenceLanguage {
  /** The word shown on the bar, as the fence wrote it (`ts`, `bash`), or null when the fence named none. */
  label: string | null;
  /** The bundled grammar it maps to, or null: the block is then drawn without colour. */
  grammar: string | null;
}

/** A fence's info string (` ```ts title=x `) → the bar's word and the bundled Shiki grammar, if any. */
export function fenceLanguage(info: string | null | undefined): FenceLanguage {
  const label = info?.split(/\s+/).find((word) => word.length > 0) ?? null;
  if (!label) return { label: null, grammar: null };
  return { label, grammar: canonical.get(label.toLowerCase()) ?? null };
}

/** A block's code without the trailing line ends a fence leaves. */
export function codeText(text: string): string {
  return text.replace(/[\r\n]+$/, '');
}

/** True when a block is small enough to colour. */
export function highlightable(text: string): boolean {
  if (text.length > MAX_HIGHLIGHT_CHARS) return false;
  let lines = 1;
  for (let at = text.indexOf('\n'); at !== -1; at = text.indexOf('\n', at + 1)) if (++lines > MAX_HIGHLIGHT_LINES) return false;
  return true;
}

/** One coloured run of a line. */
export interface CodeRun {
  text: string;
  color?: string;
  italic?: boolean;
  bold?: boolean;
}

/** Shiki's FontStyle bits. */
const Italic = 1;
const Bold = 2;

/** Shiki's per-line tokens → the runs a line draws; a line Shiki left empty stays an empty line. */
export function tokenLines(tokens: readonly (readonly { content: string; color?: string; fontStyle?: number }[])[]): CodeRun[][] {
  return tokens.map((line) => line.map((token) => {
    const run: CodeRun = { text: token.content };
    if (token.color) run.color = token.color;
    if (token.fontStyle && token.fontStyle & Italic) run.italic = true;
    if (token.fontStyle && token.fontStyle & Bold) run.bold = true;
    return run;
  }));
}

/** Plain code split into lines of one uncoloured run each, for a block not (yet) coloured. */
export function plainLines(text: string): CodeRun[][] {
  return text.split(/\r?\n/).map((line) => (line.length > 0 ? [{ text: line }] : []));
}
