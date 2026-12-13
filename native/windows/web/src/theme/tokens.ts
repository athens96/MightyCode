// The shared design tokens (native/contracts/fixtures/design-tokens.json) as CSS variables: one block per theme, picked
// by <html data-theme>. A colour is `--<token>` in kebab case (cardRaised → --card-raised); metrics are px.
import tokens from '@tokens/design-tokens.json';
import { jarvisPalette } from './jarvis';

export type Palette = Readonly<Record<string, string>>;

export function kebab(name: string): string {
  return name.replace(/[A-Z]/g, (letter) => '-' + letter.toLowerCase());
}

/** `--name: value;` for every string entry of a palette. */
export function paletteVariables(palette: Palette): string {
  return Object.entries(palette)
    .filter(([, value]) => typeof value === 'string')
    .map(([name, value]) => `--${kebab(name)}:${value};`)
    .join('');
}

/** `--<prefix>-<name>: <n>px;` for every number of a metrics group. */
export function metricVariables(prefix: string, group: Readonly<Record<string, unknown>>): string {
  return Object.entries(group)
    .filter((entry): entry is [string, number] => typeof entry[1] === 'number')
    .map(([name, value]) => `--${prefix}-${kebab(name)}:${value}px;`)
    .join('');
}

/** The system font keywords a family list may name: CSS reads them only unquoted (a quoted `-apple-system` is a family nobody has). */
const FAMILY_KEYWORDS = new Set(['-apple-system', 'BlinkMacSystemFont', 'system-ui', 'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded', 'sans-serif', 'serif', 'monospace']);

/** A design family list (`A, B C, …`) as CSS: each family quoted, the system keywords as they are. */
export function quoteFamilies(list: string): string {
  return list
    .split(',')
    .map((family) => family.trim())
    .filter((family) => family.length > 0)
    .map((family) => (FAMILY_KEYWORDS.has(family) ? family : `"${family}"`))
    .join(', ');
}

/** `#RRGGBB` at an opacity, as rgba(). */
export function hexAlpha(hex: string, opacity: number): string {
  const value = parseInt(hex.slice(1, 7), 16);
  return `rgba(${(value >> 16) & 255},${(value >> 8) & 255},${value & 255},${opacity})`;
}

/**
 * The shared motion (design-tokens.json `motion`, natural submit A2), as Mac and Windows Core DesignMetrics.Motion hold it:
 * durations in ms, the standard easing as cubic-bezier control points, the pending display's delay and shortest showing, and
 * how long a highlight stays (the queue row's flash).
 */
export const Motion = {
  quick: tokens.motion.quick,
  standard: tokens.motion.standard,
  scroll: tokens.motion.scroll,
  easing: tokens.motion.easing as readonly number[],
  pendingShowAfter: tokens.motion.pendingShowAfter,
  pendingMinVisible: tokens.motion.pendingMinVisible,
  highlight: tokens.motion.highlight,
} as const;

/**
 * A CSS cubic-bezier as a function of time 0–1 (x) to progress (y): x is solved by Newton's method, with bisection where the
 * slope is too flat, so a page animation driven by requestAnimationFrame follows the same curve as `transition-timing-function`.
 */
export function cubicBezier(points: readonly number[]): (t: number) => number {
  const [x1 = 0, y1 = 0, x2 = 1, y2 = 1] = points;
  const curve = (a: number, b: number, s: number) => 3 * a * s * (1 - s) * (1 - s) + 3 * b * s * s * (1 - s) + s * s * s;
  const slope = (a: number, b: number, s: number) => 3 * a * (1 - s) * (1 - s) + 6 * (b - a) * s * (1 - s) + 3 * (1 - b) * s * s;
  return (t: number) => {
    if (!(t > 0)) return 0;
    if (t >= 1) return 1;
    let s = t;
    for (let i = 0; i < 8; i++) {
      const error = curve(x1, x2, s) - t;
      if (Math.abs(error) < 1e-6) return curve(y1, y2, s);
      const d = slope(x1, x2, s);
      if (Math.abs(d) < 1e-6) break;
      s -= error / d;
    }
    let low = 0, high = 1;
    s = t;
    for (let i = 0; i < 40; i++) {
      const x = curve(x1, x2, s);
      if (Math.abs(x - t) < 1e-6) break;
      if (x < t) low = s; else high = s;
      s = (low + high) / 2;
    }
    return curve(y1, y2, s);
  };
}

/** The standard easing (Motion.easing) as a function. */
export const ease = cubicBezier(Motion.easing);

/** `--motion-<name>: <n>ms;` for each duration, and the easing as `--motion-easing`. */
export function motionVariables(): string {
  const durations = Object.entries(tokens.motion).filter((entry): entry is [string, number] => typeof entry[1] === 'number');
  return durations.map(([name, value]) => `--motion-${kebab(name)}:${value}ms;`).join('') + `--motion-easing:cubic-bezier(${Motion.easing.join(', ')});`;
}

/** Whether the system asks for less motion: movement is dropped, every show and hide keeps its timing (A1). */
export function reducesMotion(): boolean {
  return typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
}

/**
 * The popup standard (metrics.dialog, .omc/plans/popup-standard.md) and the settings window (metrics.settings): every number
 * as `--dialog-*` / `--settings-*` px, except the ratios and opacities, which keep their own unit — the popover's highest share
 * of the window as `vh`, the backdrop's black as a percentage per theme (`--dialog-backdrop`) — and the two shadows as written.
 */
export function dialogVariables(): { shared: string; light: string; dark: string } {
  const { popoverMaxHeightRatio, backdropOpacityLight, backdropOpacityDark, ...sizes } = tokens.metrics.dialog;
  return {
    shared: metricVariables('dialog', sizes) + metricVariables('settings', tokens.metrics.settings) +
      `--dialog-popover-max-height:${Math.round(popoverMaxHeightRatio * 100)}vh;--dialog-shadow:${tokens.metrics.dialog.shadow};--dialog-popover-shadow:${tokens.metrics.dialog.popoverShadow};`,
    light: `--dialog-backdrop:rgba(0,0,0,${backdropOpacityLight});--dialog-border:0px;`,
    dark: `--dialog-backdrop:rgba(0,0,0,${backdropOpacityDark});--dialog-border:${tokens.metrics.dialog.darkBorder}px;`,
  };
}

/** The whole style sheet of variables: metrics and fonts for both themes, then each theme's palette. */
export function tokenStyleSheet(): string {
  const metrics = tokens.metrics;
  const dialog = dialogVariables();
  const shared =
    metricVariables('radius', metrics.radius) +
    metricVariables('stroke', metrics.stroke) +
    metricVariables('type', metrics.type) +
    metricVariables('space', metrics.spacing) +
    metricVariables('inset', metrics.inset) +
    metricVariables('layout', metrics.layout) +
    paletteVariables(jarvisPalette) +
    dialog.shared +
    motionVariables() +
    `--font-body:${quoteFamilies(metrics.font.body)}, sans-serif;` +
    `--font-heading:${quoteFamilies(metrics.font.heading)}, sans-serif;` +
    `--font-mono:${quoteFamilies(metrics.font.mono)}, monospace;` +
    // The design's own families, behind a family the text setting chose (theme/text.ts).
    `--font-design-body:${quoteFamilies(metrics.font.body)}, sans-serif;` +
    `--font-design-mono:${quoteFamilies(metrics.font.mono)}, monospace;` +
    // A reply's fenced code is an always-dark editor tab in the file pane's Pierre dark colours (MC-259), in both themes.
    '--code-editor-surface:#0a0a0a;--code-editor-bar:#141922;--code-editor-line:#1f2633;--code-editor-ink:#e5e5e5;' +
    '--code-editor-label:#8fa1b8;--code-editor-number:#4b5565;--code-editor-button:rgba(255,255,255,0.08);' +
    '--code-editor-button-hover:rgba(255,255,255,0.16);--code-editor-button-ink:#c9d1dc;--code-editor-link:#6cb6ff;' +
    '--code-editor-done:#5ecf9a;--code-editor-error:#ff7b72;--code-editor-focus:#009fff;' +
    // The agents' brand marks (ProviderMark.swift), the same in both themes.
    Object.entries(tokens.windowsOnly.provider).filter((entry): entry is [string, string[]] => Array.isArray(entry[1])).map(([name, colors]) => `--provider-${name}:${colors[0]};`).join('');
  const extra = (theme: 'light' | 'dark') => {
    const subtle = tokens.windowsOnly.subtle[theme];
    const syntax = tokens.windowsOnly.syntax[theme];
    const derived = tokens.derived[theme];
    const glyphs = Object.entries(derived.tones).map(([tone, value]) => `--glyph-${tone}:${value.glyph};`).join('');
    const discs = Object.entries(derived.disc).map(([tone, value]) => `--disc-${tone}:${value.fill};--disc-${tone}-ink:${value.ink};`).join('');
    return glyphs + discs + dialog[theme] + `--line-strong:${derived.lineStrong};--primary:${derived.primary};--on-primary:${derived.onPrimary};--segment-track:${derived.segmentTrack};--segment-on:${derived.segmentOn};--subtle:${hexAlpha(subtle.color, subtle.opacity)};--syntax-keyword:${syntax.keyword};--syntax-string:${syntax.string};--syntax-number:${syntax.number};--terminal-background:${tokens.windowsOnly.terminal[theme].background};`;
  };
  return (
    `:root{${shared}}` +
    `:root[data-theme="light"]{color-scheme:light;${paletteVariables(tokens.light)}${extra('light')}}` +
    `:root[data-theme="dark"]{color-scheme:dark;${paletteVariables(tokens.dark)}${extra('dark')}}`
  );
}

/** Adds the variables to the document once. */
export function installTokens(document: Document): void {
  const style = document.createElement('style');
  style.dataset.tokens = '';
  style.textContent = tokenStyleSheet();
  document.head.appendChild(style);
}

/** "light" is light; anything else is the dark theme, as the host's DesignTokens.Palette reads it. */
export function themeName(theme: string | undefined): 'light' | 'dark' {
  return theme === 'light' ? 'light' : 'dark';
}

export const THEME_STORAGE_KEY = 'mc.theme';

/** Reads the last applied theme from storage (defaulting to dark), safe when storage is unavailable. */
export function savedTheme(storage?: Pick<Storage, 'getItem'> | null): 'light' | 'dark' {
  try {
    const store = storage === undefined ? globalThis.localStorage : storage;
    return themeName(store?.getItem(THEME_STORAGE_KEY) ?? undefined);
  } catch {
    return 'dark';
  }
}

/** Remembers the applied theme so the next launch paints it before React mounts. */
export function saveTheme(theme: 'light' | 'dark', storage?: Pick<Storage, 'setItem'> | null): void {
  try {
    const store = storage === undefined ? globalThis.localStorage : storage;
    store?.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    // Storage may be unavailable or full; the live theme still applies.
  }
}

/** The terminal's xterm palette for a theme: the fixture's windowsOnly.terminal (the Mac terminal's Ghostty themes as values). */
export function terminalPalette(theme: 'light' | 'dark') {
  return tokens.windowsOnly.terminal[theme];
}
