// Lazy Shiki highlighter core (JavaScript regex engine, no Oniguruma WASM) shared by the highlight Web Worker
// and the Node/jsdom fallback used in tests. Never statically imported on the main thread when Web Workers exist.
import { createHighlighterCore, normalizeTheme, type HighlighterCore } from 'shiki/core';
import { createJavaScriptRegexEngine } from 'shiki/engine/javascript';
import type { LanguageRegistration, ThemeRegistrationResolved } from '@shikijs/types';
import { CODE_THEME, tokenLines, type CodeRun } from './codeHighlight';

type LangLoader = () => Promise<{ default: LanguageRegistration[] }>;

/**
 * Static lazy loaders for every grammar in `BUNDLED_SHIKI_LANGUAGES` (panes/files/shikiLanguages.ts).
 * Explicit dynamic imports let Vite code-split each grammar without bundling the other ~200 Shiki grammars.
 */
export const SHIKI_LANGUAGE_LOADERS: Readonly<Record<string, LangLoader>> = {
  javascript: () => import('@shikijs/langs/javascript'),
  jsx: () => import('@shikijs/langs/jsx'),
  typescript: () => import('@shikijs/langs/typescript'),
  tsx: () => import('@shikijs/langs/tsx'),
  json: () => import('@shikijs/langs/json'),
  jsonc: () => import('@shikijs/langs/jsonc'),
  json5: () => import('@shikijs/langs/json5'),
  jsonl: () => import('@shikijs/langs/jsonl'),
  html: () => import('@shikijs/langs/html'),
  css: () => import('@shikijs/langs/css'),
  scss: () => import('@shikijs/langs/scss'),
  xml: () => import('@shikijs/langs/xml'),
  markdown: () => import('@shikijs/langs/markdown'),
  mdx: () => import('@shikijs/langs/mdx'),
  yaml: () => import('@shikijs/langs/yaml'),
  toml: () => import('@shikijs/langs/toml'),
  ini: () => import('@shikijs/langs/ini'),
  dotenv: () => import('@shikijs/langs/dotenv'),
  shellscript: () => import('@shikijs/langs/shellscript'),
  powershell: () => import('@shikijs/langs/powershell'),
  bat: () => import('@shikijs/langs/bat'),
  rust: () => import('@shikijs/langs/rust'),
  swift: () => import('@shikijs/langs/swift'),
  c: () => import('@shikijs/langs/c'),
  cpp: () => import('@shikijs/langs/cpp'),
  csharp: () => import('@shikijs/langs/csharp'),
  java: () => import('@shikijs/langs/java'),
  kotlin: () => import('@shikijs/langs/kotlin'),
  go: () => import('@shikijs/langs/go'),
  python: () => import('@shikijs/langs/python'),
  ruby: () => import('@shikijs/langs/ruby'),
  php: () => import('@shikijs/langs/php'),
  sql: () => import('@shikijs/langs/sql'),
  graphql: () => import('@shikijs/langs/graphql'),
  docker: () => import('@shikijs/langs/docker'),
  make: () => import('@shikijs/langs/make'),
  cmake: () => import('@shikijs/langs/cmake'),
  diff: () => import('@shikijs/langs/diff'),
  hcl: () => import('@shikijs/langs/hcl'),
  terraform: () => import('@shikijs/langs/terraform'),
  proto: () => import('@shikijs/langs/proto'),
  lua: () => import('@shikijs/langs/lua'),
  dart: () => import('@shikijs/langs/dart'),
  zig: () => import('@shikijs/langs/zig'),
  nix: () => import('@shikijs/langs/nix'),
  prisma: () => import('@shikijs/langs/prisma'),
  vue: () => import('@shikijs/langs/vue'),
  svelte: () => import('@shikijs/langs/svelte'),
  astro: () => import('@shikijs/langs/astro'),
  regexp: () => import('@shikijs/langs/regexp'),
  'git-commit': () => import('@shikijs/langs/git-commit'),
  'git-rebase': () => import('@shikijs/langs/git-rebase'),
  codeowners: () => import('@shikijs/langs/codeowners'),
};

async function loadTheme(theme: string): Promise<ThemeRegistrationResolved> {
  if (theme === 'pierre-light') {
    const raw = (await import('@pierre/theme/pierre-light')).default;
    return normalizeTheme(raw as unknown as Parameters<typeof normalizeTheme>[0]);
  }
  const raw = (await import('@pierre/theme/pierre-dark')).default;
  return normalizeTheme(raw as unknown as Parameters<typeof normalizeTheme>[0]);
}

let corePromise: Promise<HighlighterCore> | null = null;
let coreInstance: HighlighterCore | null = null;
const loadedLangs = new Set<string>();
const loadedThemes = new Set<string>();
const loadingLangs = new Map<string, Promise<boolean>>();
const loadingThemes = new Map<string, Promise<void>>();

async function getCore(): Promise<HighlighterCore> {
  if (coreInstance) return coreInstance;
  if (!corePromise) {
    corePromise = (async () => {
      const darkTheme = await loadTheme(CODE_THEME);
      const instance = await createHighlighterCore({
        themes: [darkTheme],
        langs: [],
        engine: createJavaScriptRegexEngine({ forgiving: true }),
      });
      loadedThemes.add(CODE_THEME);
      coreInstance = instance;
      return instance;
    })();
  }
  return corePromise;
}

async function ensureTheme(core: HighlighterCore, theme: string): Promise<string> {
  const target = theme === 'pierre-light' ? 'pierre-light' : CODE_THEME;
  if (loadedThemes.has(target)) return target;
  let pending = loadingThemes.get(target);
  if (!pending) {
    pending = loadTheme(target)
      .then((resolved) => core.loadTheme(resolved))
      .then(() => { loadedThemes.add(target); })
      .finally(() => { loadingThemes.delete(target); });
    loadingThemes.set(target, pending);
  }
  await pending;
  return target;
}

async function ensureLanguage(core: HighlighterCore, grammar: string): Promise<boolean> {
  if (loadedLangs.has(grammar)) return true;
  const loader = SHIKI_LANGUAGE_LOADERS[grammar];
  if (!loader) return false;
  let pending = loadingLangs.get(grammar);
  if (!pending) {
    pending = loader()
      .then((mod) => core.loadLanguage(mod.default))
      .then(() => {
        loadedLangs.add(grammar);
        return true;
      })
      .catch(() => false)
      .finally(() => { loadingLangs.delete(grammar); });
    loadingLangs.set(grammar, pending);
  }
  return pending;
}

/** Ensures Shiki core, theme, and grammar are loaded so synchronous tokenization can run (used by fallback & benchmarks). */
export async function prepareShiki(grammar: string, theme = CODE_THEME): Promise<boolean> {
  const core = await getCore();
  await ensureTheme(core, theme);
  return ensureLanguage(core, grammar);
}

/** Tokenizes `code` synchronously once `prepareShiki(grammar, theme)` has resolved; returns null if not ready or on error. */
export function tokenizeLoadedSync(code: string, grammar: string, theme = CODE_THEME): CodeRun[][] | null {
  const targetTheme = theme === 'pierre-light' ? 'pierre-light' : CODE_THEME;
  if (!coreInstance || !loadedLangs.has(grammar) || !loadedThemes.has(targetTheme)) return null;
  try {
    return tokenLines(coreInstance.codeToTokens(code, { lang: grammar, theme: targetTheme, tokenizeMaxLineLength: 2000 }).tokens);
  } catch {
    return null;
  }
}

/** Loads the grammar/theme lazily if needed and tokenizes `code` into `CodeRun[][]`. */
export async function tokenizeWithShiki(code: string, grammar: string, theme = CODE_THEME): Promise<CodeRun[][] | null> {
  const ready = await prepareShiki(grammar, theme);
  if (!ready) return null;
  return tokenizeLoadedSync(code, grammar, theme);
}
