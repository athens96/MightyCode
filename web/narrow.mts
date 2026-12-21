// MC-514: code the first page carries but never runs, swapped at build time for the part it does run. Each swap names the one
// importer it applies to, so nothing else changes; the tests run with the same swaps (vite.config.mts).
import { readdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Plugin } from 'vite'

const here = (file: string) => resolve(import.meta.dirname, file)
const icons = here('../native/windows/web/src/icons')
const web = '?web'

/** The icon names the web's own screens write as literals (`'folder'`, `name="x"`). */
export function webIconNames(names: readonly string[]): string[] {
  const text = readdirSync(here('src'), { recursive: true, encoding: 'utf8' })
    .filter((file) => /\.tsx?$/.test(file))
    .map((file) => readFileSync(here('src/' + file), 'utf8'))
    .join('\n')
  const literals = new Set(Array.from(text.matchAll(/['"`]([a-z0-9-]+)['"`]/g), (match) => match[1]))
  return names.filter((name) => literals.has(name))
}

export function narrowModules(): Plugin {
  return {
    name: 'mighty-narrow-modules',
    enforce: 'pre',
    async resolveId(source, importer) {
      if (!importer) return null
      const from = importer.split('?')[0] ?? importer
      // zod's JSON Schema output (src/narrow/zodJsonSchema.js).
      if (/[\\/]zod[\\/]v4[\\/]classic[\\/]schemas\.js$/.test(from) && /^\.\.\/core\/(json-schema-processors|to-json-schema)\.js$/.test(source))
        return here('src/narrow/zodJsonSchema.js')
      // X25519 without Ed25519 (src/narrow/x25519.ts), for the relay crypto only.
      if (from === here('../mobile/src/api/relay/crypto.ts') && source === '@noble/curves/ed25519') return here('src/narrow/x25519.ts')
      // The desktop's icon set has every icon of the desktop. The web's own screens get a copy with theirs; the flow view's
      // desktop components keep the whole set, in the flow's file.
      if (from.startsWith(here('src') + '/') && source.endsWith('/icons/Icon')) return resolve(icons, 'Icon.tsx') + web
      if (importer === resolve(icons, 'Icon.tsx') + web && source === './lucide') return resolve(icons, 'lucide.ts') + web
      return null
    },
    load(id) {
      if (id === resolve(icons, 'Icon.tsx') + web) return readFileSync(resolve(icons, 'Icon.tsx'), 'utf8')
      if (id !== resolve(icons, 'lucide.ts') + web) return null
      const text = readFileSync(resolve(icons, 'lucide.ts'), 'utf8')
      const rows = Array.from(text.matchAll(/^ {2}"([a-z0-9-]+)": .*,$/gm))
      if (!rows.length) throw new Error('The icon set changed shape: ' + id)
      const keep = new Set(webIconNames(rows.map((row) => row[1]!)))
      return text.replace(/^ {2}"([a-z0-9-]+)": .*,\n/gm, (row, name: string) => (keep.has(name) ? row : ''))
    },
  }
}
