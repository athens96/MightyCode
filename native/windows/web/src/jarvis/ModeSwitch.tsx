import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useServices } from '../app/context';
import { Icon } from '../icons/Icon';
import { useHostCapabilities } from '../slot/host';
import { usePageOverlay } from '../shell/overlay';
import { BetaBadge } from '../shell/parts';
import { holdAutomaticSpeech, isDictating } from '../composer/readAloud';
import { cancelJarvisCapture, toggleMode, toggleModeEvent } from './mode';
import './mode.css';

export function ModeSwitch({ jarvis = false, compact = false }: { jarvis?: boolean; compact?: boolean }) {
  const { t } = useServices();
  const host = useHostCapabilities();
  if (!host?.jarvisBeta) return null;
  const shortcut = host.platform === 'macos' ? '⇧⌘J' : 'Ctrl+Shift+J';
  const item = (isJarvis: boolean) => {
    const label = t(isJarvis ? 'jarvis.mode.assistant' : 'jarvis.mode.code');
    const current = jarvis === isJarvis;
    return (
      <button type="button" aria-pressed={current} data-testid={compact ? 'mode-jarvis-compact' : isJarvis ? 'mode-jarvis' : 'mode-code'}
        title={current ? label : label + ' (' + shortcut + ')'} onClick={current ? undefined : toggleMode}>
        <Icon name={isJarvis ? 'sparkles' : 'code-xml'} size={14} />{label}{isJarvis && <BetaBadge />}
      </button>
    );
  };
  return <div className={compact ? 'mode-switch compact' : 'mode-switch'} role="group" aria-label={t('jarvis.mode.label')}>
    {!compact && item(false)}{item(true)}
  </div>;
}

/** Keep the editors, terminal slots and unsent drafts mounted. An inert code view cannot take the dashboard's input. */
export function useJarvisMode(blocked: boolean, selected?: { paneId: string; seq: number }) {
  const { bridge, store } = useServices();
  const enabled = useHostCapabilities()?.jarvisBeta === true;
  const [active, setActive] = useState(false);
  const [dictating, setDictating] = useState(false);
  useEffect(() => {
    if (!dictating) return;
    const timer = setTimeout(() => setDictating(false), 3500);
    return () => clearTimeout(timer);
  }, [dictating]);
  const back = useRef<HTMLElement | null>(null);
  const selectedOnEntry = useRef(selected?.seq);
  const ready = useCallback(() => {
    if (blocked) return false;
    const recording = isDictating() && (!active || window.dispatchEvent(new Event(cancelJarvisCapture, { cancelable: true })));
    setDictating(recording);
    return !recording;
  }, [active, blocked]);
  const close = useCallback(() => {
    if (!ready()) return false;
    setActive(false);
    return true;
  }, [ready]);
  const navigate = useCallback(() => {
    if (!close()) return false;
    back.current = null;
    return true;
  }, [close]);
  usePageOverlay(active);
  useLayoutEffect(() => active ? holdAutomaticSpeech() : undefined, [active]);
  // Keep native attention marks for the pane covered by Jarvis. Serialize even rapid reversals
  // and clear any stale visibility after a reload of the page.
  const visibility = useRef(Promise.resolve());
  useLayoutEffect(() => {
    if (!enabled) {
      if (!active) return;
      // A replacement host may omit the beta while the dashboard is open.
      setActive(false);
    }
    visibility.current = visibility.current.then(async () => {
      await bridge.call('jarvisVisible', { visible: enabled && active });
    }).catch(() => {});
  }, [active, bridge, enabled]);
  useEffect(() => {
    if (!active || selected?.seq === selectedOnEntry.current) return;
    // A notification click is a direct request to see the pane.
    navigate();
  }, [active, selected, navigate]);
  useEffect(() => {
    if (!active && back.current) {
      const target = back.current;
      back.current = null;
      if (target.isConnected && !blocked) target.focus({ preventScroll: true });
    }
  }, [active, blocked]);
  useEffect(() => {
    if (!enabled) return;
    const toggle = () => {
      if (!store.getState().snapshot || (!active && store.getState().overlays > 0) || !ready()) return;
      if (!active) {
        selectedOnEntry.current = selected?.seq;
        back.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      }
      setActive(!active);
    };
    const escape = (event: KeyboardEvent) => {
      if (!active || blocked || event.key !== 'Escape' || event.defaultPrevented || event.isComposing || event.keyCode === 229
        || event.repeat) return;
      event.preventDefault();
      close();
    };
    window.addEventListener(toggleModeEvent, toggle);
    window.addEventListener('keydown', escape);
    return () => {
      window.removeEventListener(toggleModeEvent, toggle);
      window.removeEventListener('keydown', escape);
    };
  }, [active, blocked, close, enabled, ready, selected, store]);
  return { active, navigate, dictating: enabled && dictating };
}
