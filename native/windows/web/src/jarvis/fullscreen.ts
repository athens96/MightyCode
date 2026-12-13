import { useEffect, useMemo, useState } from 'react';
import { useServices } from '../app/context';
import { macHost } from '../shell/menu';

type WindowState = { supported: boolean; enabled: boolean };
type Display = WindowState & { pending?: boolean; failed?: boolean };
const windowed = { enabled: false, supported: false };

// macOS applies a space change asynchronously. Wait for it before reversing it, even when the person
// immediately goes back to code. All transitions for this window share the same lane.
export class JarvisWindow {
  private pending = Promise.resolve();
  private current?: (value: Display) => void;
  private changed = false;
  private busy = false;
  constructor(private readonly request: (enabled?: boolean) => Promise<WindowState>) {}

  private async set(enabled: boolean) {
    const result = await this.request(enabled);
    if (!result.supported) return result;
    // A resize may fire before NSWindow has reported its new state.
    for (let count = 0; count < 8; count++) {
      await new Promise((resolve) => setTimeout(resolve, 175));
      const actual = await this.request();
      if (actual.enabled === enabled) return actual;
    }
    throw new Error('fullscreen');
  }

  private schedule(operation: () => Promise<void>) {
    this.pending = this.pending.then(operation).catch(() => {
      this.current?.({ ...windowed, supported: true, failed: true });
    });
  }

  enter(show: (value: Display) => void) {
    this.current = show;
    this.schedule(async () => {
      if (show !== this.current) return;
      const initial = await this.request();
      if (show !== this.current) return;
      this.changed = false;
      if (!initial.supported || initial.enabled) { show(initial); return; }
      this.changed = true;
      show({ ...initial, pending: true });
      const after = await this.set(true);
      if (show === this.current) show(after);
    });
    return () => {
      this.current = undefined;
      this.schedule(async () => {
        // Never take a window out of a full screen it was already in when Jarvis opened.
        if (this.changed && (await this.request()).enabled) await this.set(false);
        this.changed = false;
      });
    };
  }

  refresh() {
    this.schedule(async () => {
      const show = this.current;
      if (!show) return;
      const actual = await this.request();
      if (show === this.current) show(actual);
    });
  }

  toggle() {
    if (this.busy) return;
    this.busy = true;
    this.schedule(async () => {
      const show = this.current;
      try {
        const before = await this.request();
        if (!before.supported || !show || show !== this.current) return;
        show({ ...before, pending: true });
        const after = await this.set(!before.enabled);
        if (show === this.current) show(after);
      } finally { this.busy = false; }
    });
  }
}

/** Alive across dashboard mounts, including StrictMode's setup / cleanup / setup. */
export function useJarvisWindow(active: boolean) {
  const { bridge } = useServices();
  const session = useMemo(() => new JarvisWindow((enabled) =>
    bridge.call<WindowState>('jarvisFullscreen', enabled === undefined ? {} : { enabled })), [bridge]);
  const [state, setState] = useState<Display>(windowed);
  useEffect(() => {
    if (!active || !macHost()) return;
    const leave = session.enter((value) => setState(value));
    let timer: ReturnType<typeof setTimeout> | undefined;
    const resize = () => {
      clearTimeout(timer);
      timer = setTimeout(() => session.refresh(), 300);
    };
    window.addEventListener('resize', resize);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('resize', resize);
      leave();
    };
  }, [session, active]);
  return { ...state, toggle: () => session.toggle() };
}
