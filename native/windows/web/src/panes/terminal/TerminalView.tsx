import { memo, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import type { RunSession } from '../../store/models';
import { useServices, useStoreSelector } from '../../app/context';
import { activeSessionId } from '../../store/store';
import { PaneShownContext } from '../../pane/shown';
import { MiddlePath } from '../../shell/parts';
import { hostCapabilities, nativeTerminal, useHostCapabilities } from '../../slot/host';
import { listenPane } from '../channel';
import { NativeSlot } from '../../slot/NativeSlot';
import { fitShown, terminalEntry } from './entries';
import { inputs, pageCovered, subscribeChoices, TerminalKeyboard, trackInputs, type FocusedElement } from './focus';
import type { TerminalFooter } from './types';

/** The footer's pushes of a terminal the platform draws (the Mac's Ghostty): the engine, the title, the folder and the grid as the host
 * reads them, where xterm's entry (registry.ts) would have taken them. */
function useNativeFooter(paneId: string, setFooter: (footer: TerminalFooter) => void): void {
  const native = (import.meta.env.MODE === 'tauri' || import.meta.env.MODE === 'test') && nativeTerminal() && hostCapabilities()?.platform === 'macos';
  useEffect(() => {
    if (!native) return;
    return listenPane('terminal', paneId, ({ message }) => { if (message.type === 'footer') setFooter(message.footer); });
  }, [native, paneId, setFooter]);
}

/**
 * MC-50: the pane's terminal takes the keyboard when the pane becomes the active one and shown, when it is chosen again, and when
 * the window comes back (focus.ts has the rules). `take` gives it (false while the terminal cannot take it yet); the returned
 * function tries a waiting request again once it can.
 */
function useTerminalKeyboard(paneId: string, shown: boolean, take: () => boolean): () => void {
  const { store } = useServices();
  const live = useStoreSelector((state) => shown && activeSessionId(state) === paneId, Object.is, !shown);
  const covered = useStoreSelector(pageCovered, Object.is, !shown);
  const taking = useRef(take);
  taking.current = take;
  const keyboard = useRef<TerminalKeyboard | null>(null);
  if (!keyboard.current) {
    keyboard.current = new TerminalKeyboard({
      read: () => ({
        focused: document.activeElement as FocusedElement | null,
        covered: pageCovered(store.getState()),
        navigating: inputs.navigating(Date.now()),
      }),
      take: () => taking.current(),
      now: () => Date.now(),
    });
  }
  useEffect(() => trackInputs(), []);
  useEffect(() => {
    keyboard.current?.observe(live, covered, document.hasFocus());
  }, [live, covered]);
  useEffect(() => {
    const choices = subscribeChoices((id) => { if (id === paneId) keyboard.current?.choose(); });
    const focused = () => keyboard.current?.windowFocused(inputs.pressedLately(Date.now()));
    window.addEventListener('focus', focused);
    return () => {
      choices();
      window.removeEventListener('focus', focused);
    };
  }, [paneId]);
  return useCallback(() => { keyboard.current?.attempt(); }, []);
}

/**
 * A terminal pane (M/LocalTerminalView.swift:67-89, M/AgentTerminalPaneView.swift:57-73; WinUI MainWindow.Terminal.cs): the
 * terminal edge to edge, under it the notice with the shell's restart button while there is one, and the footer line (engine
 * and title, working directory cut in its middle, the grid size). The shell's lifecycle stays the host's (PseudoTerminal);
 * a pane with no terminal here (a remote workspace's shell) shows `fallback` instead.
 */
export const TerminalView = memo(function TerminalView({ session, fallback }: { session: RunSession; fallback?: ReactNode }) {
  const { bridge, store, t } = useServices();
  const shown = useContext(PaneShownContext);
  const host = useRef<HTMLDivElement>(null);
  const paneId = session.id;
  const [footer, setFooter] = useState<TerminalFooter | undefined>(() => terminalEntry(paneId)?.footer);
  // In the Rust host's build, a platform that draws terminals itself (the Mac's Ghostty) gets a NativeSlot instead of xterm.js.
  useHostCapabilities();
  // There no xterm entry takes the footer's pushes: the pane listens for them itself (the Mac, D9).
  useNativeFooter(paneId, setFooter);
  const native = import.meta.env.MODE === 'tauri' && nativeTerminal();
  // MC-50: the native view takes the keyboard only once its slot's report has shown it (the host takes calls in order, so the focus
  // reaches a view that is open and shown); xterm once it is mounted in this pane.
  const slotShows = useRef(false);
  const retryKeyboard = useTerminalKeyboard(paneId, shown, () => {
    if (native) {
      if (!slotShows.current) return false;
      void bridge.call('surfaceAction', { paneId, surface: 'terminal', action: 'focus' }).catch(() => {});
      return true;
    }
    const entry = terminalEntry(paneId);
    if (!entry?.opened || !host.current || entry.root.parentElement !== host.current) return false;
    entry.terminal.focus();
    return true;
  });
  const onReported = useCallback((visible: boolean) => {
    slotShows.current = visible;
    if (visible) retryKeyboard();
  }, [retryKeyboard]);

  useEffect(() => {
    let live = true;
    void bridge.call<TerminalFooter>('terminalOpen', { paneId }).then((value) => {
      if (!live || !value) return;
      setFooter(value);
      if (!value.available) return;
      if (import.meta.env.MODE === 'tauri' && nativeTerminal()) return;
      // xterm loads with the first terminal shown (its own chunk); the host appears with the first answer, so mount after both.
      void import('./registry').then(({ ensureTerminal, mountTerminal }) => requestAnimationFrame(() => {
        if (!live || !host.current) return;
        const entry = ensureTerminal(paneId, bridge);
        entry.footerListeners.add(setFooter);
        mountTerminal(entry, host.current);
        retryKeyboard();
      }));
    }, () => {
      // A host that cannot give this pane a terminal: the pane shows what it would without one.
      if (live) setFooter({ available: false, shell: true, restart: false, restartEnabled: false, engine: '', title: '', directory: '', grid: '' });
    });
    return () => {
      live = false;
      terminalEntry(paneId)?.footerListeners.delete(setFooter);
      // The pane closed: its terminal goes with it. Hidden or in another workspace: it stays, with its buffer.
      setTimeout(() => {
        if (!store.getState().snapshot?.sessions.some((pane) => pane.id === paneId)) terminalEntry(paneId)?.dispose();
      }, 0);
    };
  }, [bridge, store, paneId, retryKeyboard]);

  const available = footer?.available ?? false;
  useEffect(() => {
    const element = host.current;
    if (!element || !available) return;
    const observer = new ResizeObserver(() => {
      const entry = terminalEntry(paneId);
      if (entry) fitShown(entry);
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [paneId, available]);

  useEffect(() => {
    const entry = terminalEntry(paneId);
    if (shown && entry) fitShown(entry);
  }, [shown, paneId]);

  if (footer && !footer.available) return <>{fallback ?? null}</>;
  return (
    <div className="terminal-pane" data-testid="terminal-pane" data-pane-terminal={paneId}>
      {native
        ? <NativeSlot paneId={paneId} surface="terminal" className="terminal-host" label={t('terminal.accessibility')} onReported={onReported} />
        : <div className="terminal-host" ref={host} aria-label={t('terminal.accessibility')} />}
      {footer?.notice && (
        <div className="terminal-notice" data-testid="terminal-notice">
          <span className="terminal-notice-text">{footer.notice}</span>
          {footer.restart && (
            <button type="button" className="terminal-restart" title={t('tooltip.terminal.restart')} disabled={!footer.restartEnabled} onClick={() => void bridge.call('terminalRestart', { paneId }).catch(() => {})}>
              {t(footer.reconnect ? 'ssh.terminal.reconnect' : 'terminal.restart')}
            </button>
          )}
        </div>
      )}
      <div className="terminal-footer" data-testid="terminal-footer">
        <span className="terminal-footer-name" title={t('tooltip.terminal.engine')}>
          <span className="terminal-footer-engine">{footer?.engine ?? ''}</span>
          {footer?.shell && footer.title && (
            <>
              <span>·</span>
              <span className="terminal-footer-title">{footer.title}</span>
            </>
          )}
        </span>
        <MiddlePath className="terminal-footer-directory" path={footer?.directory ?? ''} />
        <span className="terminal-footer-grid" title={t('tooltip.terminal.grid')}>{footer?.grid ?? ''}</span>
      </div>
    </div>
  );
});
