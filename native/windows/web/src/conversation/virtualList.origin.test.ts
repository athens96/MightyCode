// @vitest-environment jsdom
// MC-303: a windowed list re-reads its place in the scroller when content above it folds without a scroll, so it never draws
// blank rows where the viewport is.
import { act, createElement, memo, useRef, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { useVirtualList } from './virtualList';

const ROW = 74;
const VIEWPORT = 600;
const items = Array.from({ length: 200 }, (_, i) => ({ id: 'loop-' + i }));
const getKey = (item: { id: string }) => item.id;
const estimate = () => ROW;

/** What the browser would report: the scroller at the window top, scrolled `scrollTop`, the list `origin` px below its content start. */
const geometry = { scrollTop: 3000, origin: 1000 };

function useRows() {
  const rootRef = useRef<HTMLDivElement>(null);
  const list = useVirtualList({ items, getKey, estimateHeight: estimate, rootRef });
  return createElement('div', { ref: rootRef, id: 'root' }, list.visibleItems.map(({ key }) => createElement('div', { key, 'data-vkey': key })));
}

/** A list that draws again only when its own state does. */
const List = memo(function List() {
  return useRows();
});

/** A section over a list, both drawn by one component (a loop group folding above another, in the Loops tab). */
function Sections({ headerTall }: { headerTall: boolean }) {
  const rows = useRows();
  return createElement(Scroller, null, headerTall ? createElement('div', { id: 'header' }) : null, rows);
}

function Scroller({ children }: { children: ReactNode }) {
  return createElement('div', { id: 'scroller' }, children);
}

/** The rows the viewport shows: the list's own top is `scrollTop - origin` px into it. */
function inViewport(): string[] {
  const top = Math.max(0, geometry.scrollTop - geometry.origin);
  const keys: string[] = [];
  for (let i = Math.floor(top / ROW); i * ROW < top + VIEWPORT; i++) keys.push('loop-' + i);
  return keys;
}

function missingRows(host: HTMLElement): string[] {
  const drawn = new Set([...host.querySelectorAll<HTMLElement>('[data-vkey]')].map((el) => el.dataset.vkey));
  return inViewport().filter((key) => !drawn.has(key));
}

describe('useVirtualList when content above the list changes height (MC-303)', () => {
  const saved = {
    clientHeight: Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientHeight'),
    clientWidth: Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientWidth'),
    scrollTop: Object.getOwnPropertyDescriptor(Element.prototype, 'scrollTop'),
    getBoundingClientRect: HTMLElement.prototype.getBoundingClientRect,
    getComputedStyle: window.getComputedStyle,
    ResizeObserver: globalThis.ResizeObserver,
    act: (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT,
  };
  const observed = new Map<Element, ResizeObserverCallback>();
  let root: Root | null = null;
  let host: HTMLElement | null = null;

  beforeEach(() => {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    geometry.scrollTop = 3000;
    geometry.origin = 1000;
    Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get() { return this.id === 'scroller' ? VIEWPORT : 0; } });
    Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get() { return 300; } });
    Object.defineProperty(HTMLElement.prototype, 'scrollTop', { configurable: true, get() { return this.id === 'scroller' ? geometry.scrollTop : 0; }, set() {} });
    HTMLElement.prototype.getBoundingClientRect = function getBoundingClientRect(this: HTMLElement) {
      const top = this.id === 'root' ? geometry.origin - geometry.scrollTop : 0;
      return { top, left: 0, right: 300, bottom: top + VIEWPORT, width: 300, height: VIEWPORT, x: 0, y: top, toJSON() {} } as DOMRect;
    };
    window.getComputedStyle = ((element: Element) => ({ overflowY: (element as HTMLElement).id === 'scroller' ? 'auto' : 'visible', marginTop: '0', marginBottom: '0' })) as unknown as typeof getComputedStyle;
    observed.clear();
    globalThis.ResizeObserver = class {
      constructor(private readonly callback: ResizeObserverCallback) {}
      observe(element: Element) { observed.set(element, this.callback); }
      unobserve(element: Element) { observed.delete(element); }
      disconnect() { for (const [element, callback] of observed) if (callback === this.callback) observed.delete(element); }
    } as unknown as typeof ResizeObserver;
    host = document.createElement('div');
    document.body.appendChild(host);
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root?.unmount());
    host?.remove();
    root = null;
    host = null;
    for (const key of ['clientHeight', 'clientWidth'] as const) {
      if (saved[key]) Object.defineProperty(HTMLElement.prototype, key, saved[key]);
      else delete (HTMLElement.prototype as unknown as Record<string, unknown>)[key];
    }
    delete (HTMLElement.prototype as unknown as Record<string, unknown>).scrollTop;
    if (saved.scrollTop) Object.defineProperty(Element.prototype, 'scrollTop', saved.scrollTop);
    HTMLElement.prototype.getBoundingClientRect = saved.getBoundingClientRect;
    window.getComputedStyle = saved.getComputedStyle;
    globalThis.ResizeObserver = saved.ResizeObserver;
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = saved.act;
  });

  it('draws the rows in the viewport after a section above it folds in the same render', () => {
    const draw = (headerTall: boolean) => createElement(Sections, { headerTall });
    act(() => root!.render(draw(true)));
    expect(missingRows(host!)).toEqual([]);

    // The section above folds: the list moves up 1000 px inside the scroller; its scrollTop and both sizes stay.
    geometry.origin = 0;
    act(() => root!.render(draw(false)));
    expect(missingRows(host!)).toEqual([]);
  });

  it('draws the rows in the viewport when content above folds and only the content around the list changes size', () => {
    act(() => root!.render(createElement(Scroller, null, createElement('div', { id: 'content' }, createElement('div', { id: 'above' }), createElement(List)))));
    expect(missingRows(host!)).toEqual([]);

    // Something above the list folds by itself (the list does not draw again); the content holding both shrinks.
    geometry.origin = 0;
    const content = host!.querySelector('#content')!;
    const callback = observed.get(content);
    expect(callback).toBeDefined();
    act(() => callback?.([{ target: content } as unknown as ResizeObserverEntry], {} as ResizeObserver));
    expect(missingRows(host!)).toEqual([]);
  });
});
