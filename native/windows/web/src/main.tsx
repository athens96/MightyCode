import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './app/App';
import { ServicesContext } from './app/context';
import { ErrorBoundary } from './app/ErrorBoundary';
import { CaptureForm, ShortcutOption } from './shell/QuickBot';
import { hostNonce } from './bridge/tauriPort';
import { Bridge, hostPort } from './bridge/bridge';
import { devHost } from './bridge/devHost';
import type { LocaleInfo } from './bridge/protocol';
import { loadTranslator } from './i18n/locale';
import { Store } from './store/store';
import { dispatchPanePush, isPanePush } from './panes/channel';
import { applyHostPush, isHostPush } from './slot/host';
import { dispatchMenu, isMenuPush } from './shell/menu';
import { dispatchReview, isReviewPush } from './review/queue';
import { installTokens, savedTheme } from './theme/tokens';
import { installAutoTooltips } from './shell/autoTooltip';
import { installReversedTapFix } from './shell/reversedTap';
import { startLongTaskReport } from './app/longTasks';
import { startVisibilitySync } from './app/visibility';
import './styles.css';
import './conversation/conversation.css';
import './composer/composer.css';
import './composer/toolbar.css';
import './cards/cards.css';
import './mighty/mighty.css';
import './shell/shell.css';
import './panes/panes.css';
import './panes/workmap/workmap.css';
import './pane/reference.css';
import './native/native.css';
import './dialogs/dialog.css';
import './pictures/pictures.css';
import './pending/pending.css';

async function start(bridge: Bridge): Promise<void> {
  document.documentElement.dataset.theme = savedTheme();
  installTokens(document);
  // Every button shows a tooltip on hover: its own title, else the words it already shows or speaks (shell/autoTooltip.ts).
  installAutoTooltips(document);
  // MC-193: a Mac tap-to-click that WebKit hands over reversed (with a non-Latin input source) loses its click; it is pressed anyway.
  installReversedTapFix(document);
  const store = new Store();
  // MC-301: frame batches from the host apply all messages in order and notify store subscribers once per frame.
  bridge.onBatch((run) => store.batch(run));
  let resyncing = false;
  store.subscribe(() => {
    if (store.getState().needsResync && !resyncing) {
      resyncing = true;
      void bridge.call('resyncSnapshot').catch(() => {}).finally(() => {
        resyncing = false;
      });
    }
  });
  // A terminal's output and the work map's state go to the pane that listens, not through the store (panes/channel.ts). The Rust
  // host's `host` push (what it draws natively) goes to its own slice (slot/host.ts); the C# build has no such branch.
  // The Mac's menu bar pushes the items that are page UI (shell/menu.ts), in the Rust host's build only. The review queue's model
  // goes to its own holder (review/queue.ts).
  bridge.onPush((message) => (import.meta.env.MODE === 'tauri' && isHostPush(message) ? applyHostPush(message)
    : import.meta.env.MODE === 'tauri' && isMenuPush(message) ? dispatchMenu(message)
    : isReviewPush(message) ? dispatchReview(message)
    : isPanePush(message) ? dispatchPanePush(message) : store.dispatch(message)));
  window.addEventListener('error', (event) => void bridge.call('log', { level: 'error', message: String(event.message) }).catch(() => {}));
  window.addEventListener('unhandledrejection', (event) => {
    const reason = event.reason instanceof Error ? (event.reason.stack || event.reason.message) : String(event.reason);
    void bridge.call('log', { level: 'error', message: 'unhandledrejection: ' + reason }).catch(() => {});
  });
  const locale = await bridge.call<LocaleInfo>('getLocale');
  document.documentElement.lang = locale.language;
  const t = await loadTranslator(locale.language);
  const element = document.getElementById('root');
  if (!element) throw new Error('#root is missing');
  createRoot(element).render(
    <StrictMode>
      <ServicesContext.Provider value={{ bridge, store, t }}>
        <ErrorBoundary scope="app">
          <App />
        </ErrorBoundary>
      </ServicesContext.Provider>
    </StrictMode>,
  );
  // MC-299: the page's long tasks for the host's everyday perf.log line (app/longTasks.ts), in the Rust host's build only.
  if (import.meta.env.MODE === 'tauri') startLongTaskReport((report) => void bridge.call('perfLongTasks', report).catch(() => {}));
  // The host sends the whole state only after this, so nothing pushed before the store listens is lost.
  await bridge.call('ready');
  if (import.meta.env.MODE === 'tauri' && localStorage.getItem('botQuickShortcut') === 'true') {
    void bridge.call('botQuickShortcut', { enabled: true }).catch(() => {}); // The quick form shows conflicts.
  }
  // MC-301: tell the host when the window hides or becomes visible so hidden pushes slow down and catch up on return.
  if (import.meta.env.MODE === 'tauri') startVisibilitySync((hidden) => void bridge.call('pageVisibility', { hidden }).catch(() => {}));
}

async function capture() {
  const { invoke } = await import('@tauri-apps/api/core');
  const call = <T,>(action: string, args = {}) => invoke<T>('capture', { nonce: hostNonce(), action, args });
  const { language, bots } = await call<{ language: string; bots: import('./shell/types').SidebarBot[] }>('init');
  document.documentElement.lang = language;
  document.documentElement.dataset.theme = savedTheme();
  installTokens(document);
  const t = await loadTranslator(language);
  createRoot(document.getElementById('root')!).render(<CaptureForm bots={bots} t={t}
    initial={{ paneId: bots[0]?.id ?? '', text: '', files: [] }}
    shortcut={<ShortcutOption t={t} change={enabled => call<boolean>('shortcut', { enabled })} />}
    close={() => void call('close')} sendRequest={args => call<boolean>('send', args)} />);
}

if (import.meta.env.MODE === 'tauri' && (window as Window & { __MIGHTY_CAPTURE__?: boolean }).__MIGHTY_CAPTURE__) {
  void capture().catch(error => { document.body.textContent = String(error); });
} else {
  const bridge = new Bridge(hostPort() ?? devHost());
  void start(bridge).catch((error: unknown) => bridge.call('log', { level: 'error', message: 'start failed: ' + String(error) }).catch(() => {}));
}
