import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { defineConfig } from 'vite'
import { browserLabels } from '../native/windows/web/src/i18n/browser.ts'
import metadata from './package-lock.json' with { type: 'json' }
import { relayAddress } from './relay-address.mts'
const { version } = metadata

const release = process.env.MIGHTY_WEB_BUILD
if (release && !/^[a-z0-9][a-z0-9._-]{0,62}$/.test(release)) throw new Error('Invalid release ID')
const here = (file: string) => resolve(import.meta.dirname, file)
relayAddress(process.env.VITE_MIGHTY_RELAY)

// Keep the native and phone dictionaries out of the browser bundle.
const labels = ['en', 'ko', 'ja', 'zh'].map((language) => {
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

export default defineConfig({
  plugins: [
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
    __APP_LABELS__: JSON.stringify(labels),
  },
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
        here('../native/windows/web/src/icons'),
        here('../native/contracts/fixtures'),
        here('../native/windows/web/src/assets'),
        here('../mobile/src/api'),
        here('../locales'),
      ],
    },
  },
  build: {
    target: 'es2022',
    assetsInlineLimit: 0,
    license: { fileName: 'licenses.txt' },
    rolldownOptions: { output: { codeSplitting: { groups: [{ name: 'vendor', test: /node_modules/ }] } } },
  },
})
