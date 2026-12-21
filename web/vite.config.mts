/// <reference types="vitest/config" />
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { defineConfig, loadEnv, type Plugin, type UserConfig } from 'vite'
import { browserLabels } from '../native/windows/web/src/i18n/browser.ts'
import { deskModules, deskScopeCss, flowAssets, flowCoverage, flowPurge } from './flowBuild.mts'
import { narrowModules } from './narrow.mts'
import { relayAddress } from './relay-address.mts'

const release = process.env.MIGHTY_WEB_BUILD
if (release && !/^[a-z0-9][a-z0-9._-]{0,62}$/.test(release)) throw new Error('Invalid release ID')
const here = (file: string) => resolve(import.meta.dirname, file)
// MC-508: the page shows Mighty Code's version (the repository's VERSION), not the web package's own number.
const version = readFileSync(here('../VERSION'), 'utf8').trim()
if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error('Invalid VERSION')

// Keep the native and phone dictionaries out of the browser bundle.
const languages = ['en', 'ko', 'ja', 'zh']
const labels = languages.map((language) => {
  const locale = JSON.parse(readFileSync(here('../locales/' + language + '.json'), 'utf8'))
  const shared = Object.fromEntries(
    Object.entries(locale).filter(
      ([key]) =>
        key.startsWith('phone.relay.') ||
        /^loop\.ui\.(state|stop|phase|outcome|action|round|notes|pause|progress\.state)\./.test(key) ||
        [
          'phone.loops.disabled',
          'phone.loops.stopConfirmTitle',
          'phone.loops.stopConfirmBody',
          'loop.ui.startButton',
          'loop.ui.noWorkspaceToStart',
          'loop.ui.create.workspace',
          'loop.ui.create.goal',
          'loop.ui.create.goalPlaceholder',
          'loop.ui.create.goalRequired',
          'loop.ui.create.commandRequired',
          'loop.ui.create.limits',
          'loop.ui.create.maxIterations',
          'loop.ui.create.maxMinutes',
          'loop.ui.create.maxMinutesHelp',
          'loop.ui.stat.iterations',
          'loop.ui.stat.cost',
          'loop.ui.criteria.label',
          'loop.ui.iterationNumber',
          'loop.ui.timeline.empty',
          'loop.ui.iteration.changedFiles',
          'loop.ui.remote.empty',
          'sidebar.workspacesHeader',
          'phone.tabs.bots',
          'loop.ui.tab',
          'common.cancel',
          'common.close',
          'settings.mobileRemote.connectedBadge',
          'permission.allowOnce',
          'permission.deny',
          'permission.bar.thisRequestOnly',
          'phone.questionnaire.multiple',
          'phone.questionnaire.single',
          'phone.questionnaire.submit',
          'phone.questionnaire.hintSubmit',
          'phone.questionnaire.customLabel',
          'phone.questionnaire.cancel',
          'phone.questionnaire.partial',
          'plan.card.approveConfirm',
          'plan.card.revise',
          'plan.card.hint',
          'plan.card.cancel',
          'phone.pair.connect',
          'phone.composer.stop',
          'automation.history.retry',
          'phone.questionnaire.back',
        ].includes(key),
    ),
  )
  return { ...shared, ...browserLabels(locale) }
})

// MC-514: each language's words are a file of their own and the page loads only its own before the first render (i18n.ts).
// A word a language lacks is the English one, as the page read it when all four were in its first file.
const labelsId = 'virtual:app-labels/'
function appLabels(): Plugin {
  return {
    name: 'mighty-app-labels',
    resolveId(source) {
      return source.startsWith(labelsId) ? '\0' + labelsId + 'words-' + source.slice(labelsId.length) + '.js' : null
    },
    load(id) {
      if (!id.startsWith('\0' + labelsId)) return null
      const index = languages.indexOf(id.slice(1 + labelsId.length + 'words-'.length, -3))
      if (index < 0) throw new Error('Unknown page language ' + id)
      return 'export default ' + JSON.stringify({ ...labels[0], ...labels[index] })
    },
  }
}

// The flow view's entry: the desktop components it draws, and the words they use, are found from here (flowBuild.mts).
const flowEntries = [here('src/Flow.tsx')]
// The desktop screens' rules the flow never draws stay out of its style sheet (MC-514).
const purge = flowPurge(flowEntries)

const config: UserConfig = {
  // One tsconfig for every file, also the desktop and phone modules the web imports (whose own extend Expo's).
  tsconfig: './tsconfig.json',
  plugins: [
    narrowModules(),
    appLabels(),
    deskModules(),
    flowAssets(flowEntries),
    flowCoverage(flowEntries),
    purge.check,
    {
      name: 'desktop-icon-license',
      generateBundle() {
        this.emitFile({
          type: 'asset',
          fileName: 'icons-license.txt',
          source: readFileSync(here('../native/licenses/lucide-LICENSE'), 'utf8'),
        })
      },
    },
  ],
  define: {
    __WEB_BUILD__: JSON.stringify(release ? version + ' · ' + release : version),
    __WEB_VERSION__: JSON.stringify(version),
    // The build ID the server names in X-Mighty-Build; empty in a local build, which then never looks for a newer one.
    __WEB_RELEASE__: JSON.stringify(release ?? ''),
  },
  css: { postcss: { plugins: [deskScopeCss(purge.dead)] } },
  // The desktop's code-colour worker is bundled with the same stand-ins (it answers without colours).
  worker: { format: 'es', plugins: () => [deskModules()] },
  resolve: {
    dedupe: ['react', 'react-dom', '@noble/ciphers', '@noble/curves', '@noble/hashes'],
    alias: {
      '@/api/relay/random': here('src/random.ts'),
      '@/lib/i18n': here('src/i18n.ts'),
    },
  },
  server: {
    host: '127.0.0.1',
    port: Number(process.env.PORT ?? 4256),
    strictPort: true,
    fs: {
      allow: [
        here('.'),
        here('../native/windows/web/src'),
        here('../native/contracts/fixtures'),
        here('../mobile/src/api'),
        here('../mobile/src/lib'),
        here('../locales'),
      ],
    },
  },
  // The page's words are loaded before any test, as main.tsx loads them before the first render.
  test: { setupFiles: ['./test/labels.ts'] },
  build: {
    target: 'es2022',
    assetsInlineLimit: 0,
    license: { fileName: 'licenses.txt' },
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            // The relay's ciphers load with the relay (App.tsx), after the first page (MC-514).
            { name: 'relay-vendor', test: /node_modules[\\/]@noble[\\/]/, priority: 1 },
            { name: 'vendor', test: /node_modules/ },
          ],
        },
      },
    },
  },
}

// The relay is checked as Vite reads it: from the environment or from a web/.env* file (loadEnv gives both, the environment first).
export default defineConfig(({ mode }) => {
  relayAddress(loadEnv(mode, import.meta.dirname, 'VITE_MIGHTY_').VITE_MIGHTY_RELAY)
  return config
})
