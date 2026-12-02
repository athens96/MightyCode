import { describe, expect, it } from 'vitest';
import { CLICK_WAIT_MS, installReversedTapFix, REVERSED_TAP_WINDOW_MS, ReversedTap, type TapElement } from './reversedTap';

describe('ReversedTap (MC-193)', () => {
  it('lets ordinary presses be: press, release, press again', () => {
    const taps = new ReversedTap<string>();
    expect(taps.down('start', 0)).toBeNull();
    taps.up('start', 5);
    expect(taps.down('start', 10)).toBeNull();
    taps.up('start', 15);
  });

  it('notices a release with no press before it, then a press on the same control at once', () => {
    const taps = new ReversedTap<string>();
    taps.up('start', 100);
    expect(taps.down('start', 101)).toBe('start');
    // The reversed press has no release after it: the next tap reversed again is still noticed.
    taps.up('start', 500);
    expect(taps.down('start', 502)).toBe('start');
  });

  it('is no reversed tap on another control, too late, or on no control', () => {
    const taps = new ReversedTap<string>();
    taps.up('cancel', 0);
    expect(taps.down('start', 1)).toBeNull();
    taps.up('start', 0);
    taps.up('start', 100);
    expect(taps.down('start', 100 + REVERSED_TAP_WINDOW_MS + 1)).toBeNull();
    taps.up(null, 300);
    expect(taps.down(null, 301)).toBeNull();
  });

  it('forgets the stray release once a press was cancelled', () => {
    const taps = new ReversedTap<string>();
    taps.up('start', 0);
    taps.cancel();
    expect(taps.down('start', 1)).toBeNull();
  });
});

type Listener = (event: Event) => void;

function world() {
  const listeners = new Map<string, Listener>();
  const doc = {
    addEventListener: (type: string, listener: Listener) => { listeners.set(type, listener); },
    removeEventListener: (type: string) => { listeners.delete(type); },
  } as unknown as Pick<Document, 'addEventListener' | 'removeEventListener'>;
  let now = 1000;
  const later: Array<() => void> = [];
  const clock = { now: () => now, later: (run: () => void, ms: number) => { expect(ms).toBe(CLICK_WAIT_MS); later.push(run); } };
  const button = (attributes: Record<string, string> = {}) => {
    const self: TapElement & { clicks: number } = {
      clicks: 0,
      isConnected: true,
      closest: () => self,
      contains: (other) => other === self,
      hasAttribute: (name) => name in attributes,
      getAttribute: (name) => attributes[name] ?? null,
      click() { self.clicks += 1; fire('click', self); },
    };
    return self;
  };
  const fire = (type: string, target: unknown, extra: Record<string, unknown> = {}) => listeners.get(type)?.({ target, button: 0, pointerType: 'mouse', isPrimary: true, ...extra } as unknown as Event);
  const uninstall = installReversedTapFix(doc, clock);
  return {
    listeners, button, fire, uninstall,
    tick: (ms: number) => { now += ms; },
    flush: () => { while (later.length) later.shift()!(); },
  };
}

describe('installReversedTapFix (MC-193)', () => {
  it('presses the control of a reversed tap when WebKit sends no click', () => {
    const w = world();
    const start = w.button();
    w.fire('pointerup', start);
    w.tick(1);
    w.fire('pointerdown', start);
    w.flush();
    expect(start.clicks).toBe(1);
  });

  it('presses nothing when the click came after all, or for an ordinary tap', () => {
    const w = world();
    const start = w.button();
    w.fire('pointerup', start);
    w.fire('pointerdown', start);
    w.fire('click', start);
    w.flush();
    expect(start.clicks).toBe(0);

    w.fire('pointerdown', start);
    w.fire('pointerup', start);
    w.fire('click', start);
    w.flush();
    expect(start.clicks).toBe(0);
  });

  it('leaves a disabled control alone, and a touch or a secondary button', () => {
    const w = world();
    const busy = w.button({ disabled: '' });
    w.fire('pointerup', busy);
    w.fire('pointerdown', busy);
    w.flush();
    expect(busy.clicks).toBe(0);

    const start = w.button();
    w.fire('pointerup', start, { pointerType: 'touch' });
    w.fire('pointerdown', start, { pointerType: 'touch' });
    w.fire('pointerup', start, { button: 2 });
    w.fire('pointerdown', start, { button: 2 });
    w.flush();
    expect(start.clicks).toBe(0);
  });

  it('stops listening once uninstalled', () => {
    const w = world();
    w.uninstall();
    expect(w.listeners.size).toBe(0);
  });
});
