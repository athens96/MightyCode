import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { defineConfig } from 'vite'

const here = (file: string) => resolve(import.meta.dirname, file)

// Keep the native and phone dictionaries out of the browser bundle.
const labels = ['en', 'ko', 'ja', 'zh'].map(language => {
  const locale = JSON.parse(readFileSync(here('../locales/' + language + '.json'), 'utf8'))
  return Object.fromEntries(Object.entries(locale).filter(([key]) => key.startsWith('phone.relay.') || [
    'sidebar.workspacesHeader', 'phone.tabs.bots', 'loop.ui.tab', 'common.cancel', 'common.close',
    'settings.mobileRemote.connectedBadge', 'permission.allow', 'permission.deny', 'phone.pair.connect',
    'phone.composer.stop', 'automation.history.retry', 'phone.questionnaire.back',
  ].includes(key)))
})

export default defineConfig({
  define: { __APP_LABELS__: JSON.stringify(labels) },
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
    fs: { allow: [here('.'), here('../native/windows/web/src/icons'), here('../native/contracts/fixtures'),
      here('../native/windows/web/src/assets'), here('../mobile/src/api'), here('../locales')] },
  },
  build: { target: 'es2022', assetsInlineLimit: 0 },
})
