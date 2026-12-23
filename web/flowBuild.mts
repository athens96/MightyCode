// The flow view and the loop and bot screens draw the desktop page's own components (native/windows/web/src). The build side of that:
// the desktop modules the browser must not load swapped for small stand-ins, the words those components ask for collected
// from their source, the design tokens and the desktop style sheets scoped to the flow's box, all without inline styles.
import { existsSync, readFileSync } from 'node:fs'
import { dirname, resolve, sep } from 'node:path'
import { runnerImport, type Plugin } from 'vite'

const here = (file: string) => resolve(import.meta.dirname, file)
export const deskSource = here('../native/windows/web/src')
const repo = here('..')

// Bare desktop aliases, as native/windows/web/vite.config.ts sets them.
export const deskAliases = {
  '@tokens': resolve(repo, 'native/contracts/fixtures'),
  '@mobile': resolve(repo, 'mobile/src'),
}

// Desktop modules swapped in the browser build: the Shiki tokenizer and the diff views need packages the web does not ship,
// so fenced code stays plain (the code-colour worker, bundled with these swaps too, answers every block with no colours).
const stand = (file: string) => here('src/flowStubs/' + file)
const swaps = new Map([
  [resolve(deskSource, 'conversation/shikiCore.ts'), stand('shikiCore.ts')],
  [resolve(deskSource, 'mighty/RunChanges.tsx'), stand('RunChanges.tsx')],
  // A dialog's size stays in this tab; the desktop keeps it in localStorage.
  [resolve(deskSource, 'dialogs/panelSize.ts'), stand('panelSize.ts')],
  // So do the bot list's grouping and folded groups.
  [resolve(deskSource, 'shell/botListPrefs.ts'), stand('botListPrefs.ts')],
  // The sidebar's quick request to a bot is not offered here (DeskSidebar.tsx), and keeps its last bot in localStorage.
  [resolve(deskSource, 'shell/QuickBot.tsx'), stand('QuickBot.tsx')],
  // The input box's parts for what only the computer does (DeskComposer.tsx offers none of them); the cards keep answers in sessionStorage.
  [resolve(deskSource, 'cards/Cards.tsx'), stand('composerParts.tsx')],
  [resolve(deskSource, 'composer/ComputerChat.tsx'), stand('composerParts.tsx')],
  [resolve(deskSource, 'composer/Guided.tsx'), stand('composerParts.tsx')],
  [resolve(deskSource, 'composer/SavedPromptsPanel.tsx'), stand('composerParts.tsx')],
  [resolve(deskSource, 'composer/VoiceInput.tsx'), stand('composerParts.tsx')],
])
const bareSwaps = new Map([['@pierre/diffs/react', stand('PatchDiff.tsx')]])

function resolveFile(base: string): string | undefined {
  for (const suffix of ['', '.ts', '.tsx', '/index.ts', '/index.tsx']) {
    const file = base + suffix
    if (existsSync(file) && /\.(tsx?|css|json)$/.test(file)) return file
  }
  return undefined
}

/** Points desktop imports at the browser's stand-ins and resolves the desktop's own `@tokens` and `@mobile` names. */
export function deskModules(): Plugin {
  return {
    name: 'mighty-desk-modules',
    enforce: 'pre',
    resolveId(source, importer) {
      const bare = bareSwaps.get(source)
      if (bare) return bare
      if (!importer) return null
      const from = importer.split('?')[0] ?? importer
      if (!from.startsWith(deskSource + sep)) return null
      for (const [alias, target] of Object.entries(deskAliases)) {
        if (source.startsWith(alias + '/')) return resolveFile(target + source.slice(alias.length)) ?? null
      }
      if (!source.startsWith('.')) return null
      const file = resolveFile(resolve(dirname(from), source.split('?')[0] ?? source))
      return file ? (swaps.get(file) ?? null) : null
    },
  }
}

// ── the words ──

const importPattern =
  /(?:^|[;\n])\s*(?:import|export)\s+(type\s)?(?:[^'";]*?\sfrom\s*)?['"]([^'"]+)['"]|import\(\s*['"]([^'"]+)['"]\s*\)/g

// The conversation speaks the page's own words, and the flow view it opens is an entry of its own.
const pageScreen = here('src/Conversation.tsx')

/** Every source file the entries reach through value imports, desktop and web alike (a swapped module is read through its stand-in). */
export function flowSources(entries: readonly string[]): string[] {
  const seen = new Set<string>()
  const visit = (file: string) => {
    if (seen.has(file) || file === pageScreen || !/\.tsx?$/.test(file)) return
    seen.add(file)
    const text = readFileSync(file, 'utf8')
    for (const match of text.matchAll(importPattern)) {
      if (match[1]) continue
      const spec = match[2] ?? match[3] ?? ''
      let target: string | undefined
      if (spec.startsWith('.')) target = resolveFile(resolve(dirname(file), spec))
      else {
        const alias = Object.entries(deskAliases).find(([name]) => spec.startsWith(name + '/'))
        if (alias) target = resolveFile(alias[1] + spec.slice(alias[0].length))
      }
      // A swapped module's stand-in is read instead, with the desktop modules it brings back.
      if (target) visit(swaps.get(target) ?? target)
    }
  }
  entries.forEach(visit)
  return [...seen].sort()
}

export const languages = ['en', 'ko', 'ja', 'zh'] as const
export type Language = (typeof languages)[number]
type Catalogue = Record<string, string>

/** The desktop's lookup order (i18n/locale.ts lookupOrder): the language, then English, then Korean. */
function lookupOrder(language: Language): Language[] {
  return language === 'ko' ? ['ko'] : language === 'en' ? ['en', 'ko'] : [language, 'en', 'ko']
}

/**
 * The keys the files can ask for: every literal that is a key, and every key under a prefix the code completes at run time
 * (`t('graph.view.' + mode)`). A literal `t('…')` that no catalogue has is a build error.
 */
export function flowKeys(files: readonly string[], known: Readonly<Catalogue>): string[] {
  const keys = new Set<string>()
  const prefixes = new Set<string>()
  const missing: string[] = []
  for (const file of files) {
    if (/\.test\.tsx?$/.test(file)) continue
    const text = readFileSync(file, 'utf8')
    for (const [, , key] of text.matchAll(/(['"`])([A-Za-z][\w-]*(?:\.[\w-]+)+)\1/g)) if (key && key in known) keys.add(key)
    for (const match of text.matchAll(/(['"])([A-Za-z][\w-]*(?:\.[\w-]+)*\.)\1\s*\+|`([A-Za-z][\w-]*(?:\.[\w-]+)*\.)\$\{/g)) {
      prefixes.add(match[2] ?? match[3] ?? '')
    }
    for (const [, , key] of text.matchAll(/\bt\(\s*(['"])([^'"\n]+)\1\s*[,)]/g)) {
      if (key && !(key in known)) missing.push(file.replace(repo + sep, '') + ': ' + key)
    }
  }
  if (missing.length) throw new Error('Flow view words missing from locales/:\n' + missing.join('\n'))
  for (const prefix of prefixes) for (const key of Object.keys(known)) if (prefix && key.startsWith(prefix)) keys.add(key)
  return [...keys].sort()
}

/** One catalogue per language holding just `keys`, each read in the desktop's lookup order. */
export function flowCatalogues(keys: readonly string[]): Record<Language, Catalogue> {
  const all = Object.fromEntries(
    languages.map((language) => [language, JSON.parse(readFileSync(resolve(repo, 'locales', language + '.json'), 'utf8'))]),
  ) as Record<Language, Catalogue>
  return Object.fromEntries(
    languages.map((language) => {
      const order = lookupOrder(language).map((name) => all[name])
      const words: Catalogue = {}
      for (const key of keys) {
        const value = order.map((catalogue) => catalogue[key]).find((word) => typeof word === 'string')
        if (value !== undefined) words[key] = value
      }
      return [language, words]
    }),
  ) as Record<Language, Catalogue>
}

// ── the looks ──

/** Where the desktop's style rules apply: the flow's box, and the dialogs the desktop components put straight into <body>. */
export const deskScope = ':is(.desk-flow, body > :not(#root))'
/**
 * A dialog's own box is a child of <body> after #root (a portal), not inside one, so each rule also applies to the element it
 * names when that element is such a child: `.dialog-backdrop` must reach the backdrop itself for its `position: fixed`.
 */
const portal = '#root ~ '

interface CssRule {
  selector: string
  selectors: string[]
  parent?: { type: string; name?: string }
  remove(): void
}
interface CssAtRule {
  name: string
  nodes?: unknown[]
  remove(): void
}
interface CssRoot {
  source?: { input?: { file?: string } }
  walkRules(visit: (rule: CssRule) => void): void
  walkAtRules(visit: (rule: CssAtRule) => void): void
}

/** Rewrites one desktop selector so it matches only inside the scope. */
export function scopeSelector(selector: string): string {
  return selector
    .split(/,(?![^(]*\))/)
    .map((part) => {
      const trimmed = part.trim()
      // A state of the whole page (`:root[data-theme="dark"]`, `:root[data-page-hidden="true"]`) stays on <html>.
      const page = /^:root((?:\[[^\]]+\])+)/.exec(trimmed)
      if (page) {
        const rest = trimmed.slice(page[0].length).trim()
        const state = ':root' + page[1] + ' '
        return rest ? state + deskScope + ' ' + rest + ', ' + state + portal + rest : state + deskScope
      }
      if (/^(?::root|html|body|#root)$/.test(trimmed)) return deskScope
      return deskScope + ' ' + trimmed + ', ' + portal + trimmed
    })
    .join(', ')
}

// ── what the flow never draws ──

/**
 * MC-514: the desktop screens the flow view does not include. A desktop rule is left out of the flow's style sheet only when each
 * of its selectors needs a class of one of these screens that no source file of the flow view names (flowSources), so a screen
 * the flow starts to draw keeps its rules. flowPurge's check then fails the build if the shipped code names a class left out.
 */
const unusedScreens = /^(sidebar|dashboard|login|split|context-menu)(-|$)/

/** Whether `text` (source code) names the class: as a word, or by a prefix the code completes (`'sidebar-' + x`, `sidebar-${x}`). */
export function namesClass(text: string, name: string): boolean {
  const escape = (part: string) => part.replace(/[-]/g, '\\-')
  if (new RegExp('(?<![\\w-])' + escape(name) + '(?![\\w-])').test(text)) return true
  for (let i = name.indexOf('-'); i > 0; i = name.indexOf('-', i + 1)) {
    if (new RegExp('(?<![\\w-])' + escape(name.slice(0, i + 1)) + '(?:[\'"`]|\\$\\{)').test(text)) return true
  }
  return false
}

/** The classes a selector needs: those outside any `:not()`, `:is()`, `:where()` or `:has()`, which may match without them. */
export function neededClasses(selector: string): string[] {
  let bare = selector
  for (let last = ''; last !== bare; ) {
    last = bare
    bare = bare.replace(/:[a-z-]+\([^()]*\)/g, '')
  }
  return Array.from(bare.matchAll(/\.(-?[_a-zA-Z][\w-]*)/g), (match) => match[1]!)
}

export function flowPurge(entries: readonly string[]) {
  const left = new Set<string>()
  let text: string | undefined
  const unused = (name: string) => {
    text ??= flowSources(entries)
      .map((file) => readFileSync(file, 'utf8'))
      .join('\n')
    return unusedScreens.test(name) && !namesClass(text, name)
  }
  /** Whether no element the flow draws can match the selector. */
  const dead = (selector: string) => {
    const gone = neededClasses(selector).filter(unused)
    gone.forEach((name) => left.add(name))
    return gone.length > 0
  }
  /** A build error when the shipped code names a class whose rules were left out. */
  const check: Plugin = {
    name: 'mighty-flow-purge-check',
    apply: 'build',
    generateBundle(_, bundle) {
      const code = Object.values(bundle)
        .map((file) => (file.type === 'chunk' ? file.code : ''))
        .join('\n')
      const named = [...left].filter((name) => new RegExp('[\'"` ]' + name.replace(/[-]/g, '\\-') + '[\'"` ]').test(code))
      if (named.length) this.error('Flow style rules left out for classes the code names: ' + named.join(', '))
    },
  }
  return { dead, check }
}

/**
 * A PostCSS plugin: every rule of a desktop style sheet scoped to the flow (keyframes left as they are). With `dead`, a selector
 * no element of the flow can match is left out first (flowPurge).
 */
export function deskScopeCss(dead?: (selector: string) => boolean) {
  return {
    postcssPlugin: 'mighty-desk-scope',
    Once(root: CssRoot) {
      const file = root.source?.input?.file ?? ''
      if (!file.startsWith(deskSource + sep)) return
      root.walkRules((rule) => {
        if (rule.parent?.type === 'atrule' && /keyframes$/.test(rule.parent.name ?? '')) return
        if (dead) {
          const kept = rule.selectors.filter((selector) => !dead(selector))
          if (!kept.length) return rule.remove()
          if (kept.length < rule.selectors.length) rule.selectors = kept
        }
        rule.selector = scopeSelector(rule.selector)
      })
      if (dead) root.walkAtRules((rule) => void (/^(media|supports|container|layer)$/.test(rule.name) && rule.nodes?.length === 0 && rule.remove()))
    },
  }
}

const tokensId = 'virtual:desk-tokens.css'
/** Each group of screens with words of its own: the flow view, and the loop and bot screens. */
export type ScreenGroup = 'flow' | 'desk'
const labelsId = /^\0virtual:(flow|desk)-labels\/(\w+)\.js$/

/**
 * The design tokens as a style sheet of the flow (the desktop installs them with an inline <style>, which the site's CSP
 * refuses), and each group's words per language as modules of their own (`virtual:flow-labels/ko`), so the page loads only its
 * language's.
 */
export function flowAssets(groups: Readonly<Record<ScreenGroup, readonly string[]>>): Plugin {
  const words: Partial<Record<ScreenGroup, Record<Language, Catalogue>>> = {}
  const catalogues = (group: ScreenGroup) => {
    let made = words[group]
    if (!made) {
      const known = { ...JSON.parse(readFileSync(resolve(repo, 'locales/ko.json'), 'utf8')), ...JSON.parse(readFileSync(resolve(repo, 'locales/en.json'), 'utf8')) }
      made = words[group] = flowCatalogues(flowKeys(flowSources(groups[group]), known))
    }
    return made
  }
  return {
    name: 'mighty-flow-assets',
    resolveId(source) {
      if (source === tokensId) return '\0' + tokensId
      if (/^virtual:(flow|desk)-labels\//.test(source)) return '\0' + source + '.js'
      return null
    },
    async load(id) {
      if (id === '\0' + tokensId) {
        const { module } = await runnerImport<typeof import('../native/windows/web/src/theme/tokens.ts')>(
          resolve(deskSource, 'theme/tokens.ts'),
          { configFile: false, logLevel: 'silent', resolve: { alias: deskAliases } },
        )
        return module
          .tokenStyleSheet()
          .replaceAll(':root[data-theme="light"]{', ':root[data-theme="light"] ' + deskScope + '{')
          .replaceAll(':root[data-theme="dark"]{', ':root[data-theme="dark"] ' + deskScope + '{')
          .replaceAll(':root{', deskScope + '{')
      }
      const [, group, language] = labelsId.exec(id) ?? []
      if (group) {
        const catalogue = catalogues(group as ScreenGroup)[language as Language]
        if (!catalogue) throw new Error('Unknown flow language ' + language)
        return 'export default ' + JSON.stringify(catalogue)
      }
      return null
    },
  }
}

/** A build error when the bundle holds a desktop module the word scan did not read (an import it could not follow). */
export function flowCoverage(entries: readonly string[]): Plugin {
  return {
    name: 'mighty-flow-coverage',
    apply: 'build',
    buildEnd(error) {
      if (error) return
      const read = new Set(flowSources(entries))
      const unread = [...this.getModuleIds()].filter(
        (id) => id.startsWith(deskSource + sep) && /\.tsx?$/.test(id) && !read.has(id) && !swaps.has(id),
      )
      if (unread.length) this.error('Flow view modules whose words were not collected:\n' + unread.join('\n'))
    },
  }
}
