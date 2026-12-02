// MC-193: a tap that loses its click. On the Mac, with tap-to-click and an input source other than the plain Latin one (Japanese,
// Chinese, Korean…) while a text field has the focus, WebKit hands the page one tap in reverse — pointerup, mouseup, then pointerdown,
// mousedown — and no `click` follows (WebKit bug 219670, open as of 2026-10). The loop create sheet's 시작 after typing the goal was the
// one people met: it needed a second tap. The page cannot reorder what WebKit sends, so it notices the reversed tap (a release with no
// press before it, then a press on the same control at once) and, when no click comes, presses that control itself.

/** The controls a reversed tap is made good on: what a click activates. */
export const TAP_CONTROLS = 'button, [role="button"], [role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"], [role="tab"], [role="option"], [role="switch"], [role="checkbox"], [role="radio"], a[href], summary, input[type="checkbox"], input[type="radio"], input[type="button"], input[type="submit"]';

/** How close the press follows the stray release to be the same tap (ms): WebKit sends both at once. */
export const REVERSED_TAP_WINDOW_MS = 150;
/** How long the page waits for a click of its own before pressing the control (ms). */
export const CLICK_WAIT_MS = 80;

/** Tells a reversed tap from ordinary presses: fed every primary-button pointer press and release in order. */
export class ReversedTap<Control = unknown> {
  private pressed = false;
  private stray: { control: Control | null; at: number } | null = null;

  /** A press on `control` (null: on no control) at `now`; returns the control to press when this press ends a reversed tap. */
  down(control: Control | null, now: number): Control | null {
    const stray = this.stray;
    this.stray = null;
    if (stray && control !== null && stray.control === control && now - stray.at <= REVERSED_TAP_WINDOW_MS) {
      // No release follows a reversed press: the pointer is up already.
      this.pressed = false;
      return control;
    }
    this.pressed = true;
    return null;
  }

  /** A release over `control` at `now`: one with no press before it may be the first half of a reversed tap. */
  up(control: Control | null, now: number): void {
    this.stray = this.pressed ? null : { control, at: now };
    this.pressed = false;
  }

  /** The press was taken away (pointercancel, the window lost the focus). */
  cancel(): void {
    this.pressed = false;
    this.stray = null;
  }
}

/** The little of an element the installer reads (an `Element` in the page, a plain object in the tests). */
export interface TapElement {
  readonly isConnected?: boolean;
  closest(selector: string): TapElement | null;
  contains(other: unknown): boolean;
  hasAttribute(name: string): boolean;
  getAttribute(name: string): string | null;
  click(): void;
  readonly disabled?: boolean;
}

interface PointerLike { target: unknown; button?: number; pointerType?: string; isPrimary?: boolean }

function controlOf(target: unknown): TapElement | null {
  const element = target as Partial<TapElement> | null;
  return element && typeof element.closest === 'function' ? element.closest(TAP_CONTROLS) : null;
}

function pressable(control: TapElement): boolean {
  return control.isConnected !== false && control.disabled !== true && !control.hasAttribute('disabled') && control.getAttribute('aria-disabled') !== 'true';
}

/** Listens on `doc` for reversed taps and presses the tapped control when no click comes. Returns the uninstall. */
export function installReversedTapFix(
  doc: Pick<Document, 'addEventListener' | 'removeEventListener'>,
  clock: { now(): number; later(run: () => void, ms: number): void } = { now: () => Date.now(), later: (run, ms) => { setTimeout(run, ms); } },
): () => void {
  const taps = new ReversedTap<TapElement>();
  let waiting: { control: TapElement; clicked: boolean } | null = null;
  // Only a mouse or trackpad's main button: a touch screen or a pen has no tap-to-click to reverse.
  const counts = (event: PointerLike) => (event.pointerType === undefined || event.pointerType === 'mouse') && (event.button ?? 0) === 0 && event.isPrimary !== false;

  const onDown = (event: Event) => {
    const pointer = event as unknown as PointerLike;
    if (!counts(pointer)) return;
    const control = taps.down(controlOf(pointer.target), clock.now());
    if (!control) return;
    const wait = { control, clicked: false };
    waiting = wait;
    clock.later(() => {
      if (waiting === wait) waiting = null;
      if (!wait.clicked && pressable(control)) control.click();
    }, CLICK_WAIT_MS);
  };
  const onUp = (event: Event) => {
    const pointer = event as unknown as PointerLike;
    if (counts(pointer)) taps.up(controlOf(pointer.target), clock.now());
  };
  const onCancel = () => taps.cancel();
  const onClick = (event: Event) => {
    if (waiting && waiting.control.contains(event.target)) waiting.clicked = true;
  };

  doc.addEventListener('pointerdown', onDown, true);
  doc.addEventListener('pointerup', onUp, true);
  doc.addEventListener('pointercancel', onCancel, true);
  doc.addEventListener('click', onClick, true);
  return () => {
    doc.removeEventListener('pointerdown', onDown, true);
    doc.removeEventListener('pointerup', onUp, true);
    doc.removeEventListener('pointercancel', onCancel, true);
    doc.removeEventListener('click', onClick, true);
  };
}
