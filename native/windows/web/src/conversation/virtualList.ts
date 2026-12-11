// Shared list windowing helpers and hook built on conversation/virtual.ts (MC-303).
// Windows lists only once they grow past VIRTUAL_LIST_THRESHOLD rows so small lists keep identical DOM and zero observer cost.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { HeightCache, visibleRange } from './virtual';

/** Lists with at most this many rows render directly without windowing overhead. */
export const VIRTUAL_LIST_THRESHOLD = 50;

/** Extra px rendered above and below the visible scroll viewport. */
export const DEFAULT_LIST_OVERSCAN_PX = 400;

/** Fallback viewport height (px) used before layout measurement or in SSR benchmarks. */
export const DEFAULT_LIST_VIEWPORT_HEIGHT = 600;

/** Builds prefix-sum offsets where offsets[i] is item i's top and offsets[n] is total height. */
export function listOffsets<T>(items: readonly T[], height: (item: T, index: number) => number): Float64Array {
  const offsets = new Float64Array(items.length + 1);
  for (let i = 0; i < items.length; i++) {
    offsets[i + 1] = offsets[i]! + Math.max(1, height(items[i]!, i));
  }
  return offsets;
}

export interface ListWindowOptions<T> {
  items: readonly T[];
  getKey: (item: T, index: number) => string;
  estimateHeight: (item: T, index: number) => number;
  heights?: HeightCache;
  width?: number;
  scrollTop: number;
  viewportHeight: number;
  overscan?: number;
  threshold?: number;
  enabled?: boolean;
}

export interface ListWindow {
  windowed: boolean;
  start: number;
  end: number;
  topPad: number;
  bottomPad: number;
  totalHeight: number;
  offsets: Float64Array | null;
}

/** Pure window calculation reusing `visibleRange` from `conversation/virtual.ts`. */
export function computeListWindow<T>({
  items,
  getKey,
  estimateHeight,
  heights,
  width = 0,
  scrollTop,
  viewportHeight,
  overscan = DEFAULT_LIST_OVERSCAN_PX,
  threshold = VIRTUAL_LIST_THRESHOLD,
  enabled = true,
}: ListWindowOptions<T>): ListWindow {
  if (!enabled || items.length <= threshold) {
    return { windowed: false, start: 0, end: items.length, topPad: 0, bottomPad: 0, totalHeight: 0, offsets: null };
  }
  const offsets = listOffsets(items, (item, index) => heights?.get(getKey(item, index), width) ?? estimateHeight(item, index));
  const totalHeight = offsets[items.length] ?? 0;
  const effectiveViewport = viewportHeight > 0 ? viewportHeight : DEFAULT_LIST_VIEWPORT_HEIGHT;
  const [start, end] = visibleRange(offsets, scrollTop, effectiveViewport, overscan);
  const topPad = offsets[start] ?? 0;
  const bottomPad = Math.max(0, totalHeight - (offsets[end] ?? totalHeight));
  return { windowed: true, start, end, topPad, bottomPad, totalHeight, offsets };
}

/** Computes the target scrollTop to bring item `index` into view inside a scroller of `viewportHeight`. */
export function scrollTopForIndex(
  offsets: Float64Array,
  index: number,
  currentScrollTop: number,
  viewportHeight: number,
  align: 'nearest' | 'center' = 'nearest',
): number {
  const count = offsets.length - 1;
  if (count <= 0) return 0;
  const clamped = Math.max(0, Math.min(count - 1, index));
  const itemTop = offsets[clamped]!;
  const itemBottom = offsets[clamped + 1]!;
  if (align === 'center') {
    const itemHeight = itemBottom - itemTop;
    return Math.max(0, itemTop - Math.max(0, (viewportHeight - itemHeight) / 2));
  }
  if (itemTop < currentScrollTop) return itemTop;
  if (itemBottom > currentScrollTop + viewportHeight) return Math.max(0, itemBottom - viewportHeight);
  return currentScrollTop;
}

/** Finds the nearest vertically scrollable ancestor of `element`. */
export function findScrollContainer(element: HTMLElement | null): HTMLElement | null {
  if (!element || typeof getComputedStyle !== 'function') return null;
  for (let node = element.parentElement; node; node = node.parentElement) {
    const overflowY = getComputedStyle(node).overflowY;
    if (overflowY === 'auto' || overflowY === 'scroll' || overflowY === 'overlay') return node;
  }
  return null;
}

/** Vertical distance from `ancestor`'s scroll origin (scrollTop === 0) to `element`'s top edge. */
function offsetTopInScroller(element: HTMLElement, ancestor: HTMLElement): number {
  if (element === ancestor) return 0;
  return element.getBoundingClientRect().top - ancestor.getBoundingClientRect().top + ancestor.scrollTop;
}

export interface UseVirtualListOptions<T> {
  items: readonly T[];
  getKey: (item: T, index: number) => string;
  estimateHeight: (item: T, index: number) => number;
  /** The scrolling element itself, if this component owns it. */
  scrollRef?: RefObject<HTMLElement | null>;
  /** The list wrapper element inside an ancestor scroller (used when `scrollRef` is omitted or differs). */
  rootRef?: RefObject<HTMLElement | null>;
  overscan?: number;
  threshold?: number;
  initialViewportHeight?: number;
  enabled?: boolean;
}

export interface VirtualListResult<T> extends ListWindow {
  visibleItems: { item: T; index: number; key: string }[];
  /** Ref callback for each mounted row wrapper (`data-vkey={key}`) to record measured heights. */
  observeRow: (element: HTMLElement | null) => (() => void) | undefined;
  /** Scrolls the list so `index` is in view and immediately updates the visible window. */
  scrollToIndex: (index: number, align?: 'nearest' | 'center') => void;
}

/** Measures an element's outer vertical footprint including vertical margins when present. */
function measureOuterBlockSize(el: HTMLElement, record: ResizeObserverEntry): number {
  const borderBox = Math.ceil(record.borderBoxSize?.[0]?.blockSize ?? el.offsetHeight);
  if (typeof getComputedStyle !== 'function') return borderBox;
  const style = getComputedStyle(el);
  const mt = Number.parseFloat(style.marginTop) || 0;
  const mb = Number.parseFloat(style.marginBottom) || 0;
  return Math.ceil(borderBox + mt + mb);
}

/**
 * Windowing hook for long lists (> `threshold` rows). Measures rendered rows via `ResizeObserver`
 * into a `HeightCache` and provides a referentially stable `scrollToIndex` callback.
 */
export function useVirtualList<T>({
  items,
  getKey,
  estimateHeight,
  scrollRef,
  rootRef,
  overscan = DEFAULT_LIST_OVERSCAN_PX,
  threshold = VIRTUAL_LIST_THRESHOLD,
  initialViewportHeight = DEFAULT_LIST_VIEWPORT_HEIGHT,
  enabled = true,
}: UseVirtualListOptions<T>): VirtualListResult<T> {
  const active = enabled && items.length > threshold;
  const [heights] = useState(() => new HeightCache());
  const widthRef = useRef(0);
  const frameRef = useRef(0);
  const [version, setVersion] = useState(0);
  const [view, setView] = useState({ top: 0, height: initialViewportHeight, width: 0 });
  const scrollerRef = useRef<HTMLElement | null>(null);

  const rowObserverRef = useRef<ResizeObserver | null>(null);
  const getRowObserver = useCallback(() => {
    if (rowObserverRef.current) return rowObserverRef.current;
    if (typeof ResizeObserver === 'undefined') return null;
    rowObserverRef.current = new ResizeObserver((records) => {
      let changed = false;
      for (const record of records) {
        const el = record.target as HTMLElement;
        const key = el.dataset.vkey;
        if (!key || !el.isConnected) continue;
        const measured = measureOuterBlockSize(el, record);
        if (measured > 0 && heights.set(key, widthRef.current, measured)) changed = true;
      }
      if (!changed) return;
      if (typeof cancelAnimationFrame === 'function') cancelAnimationFrame(frameRef.current);
      if (typeof requestAnimationFrame === 'function') {
        frameRef.current = requestAnimationFrame(() => setVersion((v) => v + 1));
      } else {
        setVersion((v) => v + 1);
      }
    });
    return rowObserverRef.current;
  }, [heights]);

  useEffect(() => () => {
    if (typeof cancelAnimationFrame === 'function' && frameRef.current) cancelAnimationFrame(frameRef.current);
    rowObserverRef.current?.disconnect();
    rowObserverRef.current = null;
  }, []);

  const observeRow = useCallback((element: HTMLElement | null) => {
    if (!active || !element) return undefined;
    const observer = getRowObserver();
    if (!observer) return undefined;
    observer.observe(element);
    return () => observer.unobserve(element);
  }, [active, getRowObserver]);

  // MC-303: the list's place in its scroller moves when content above it folds or grows without a scroll (a loop group above,
  // what is above LoopDetail's turns). Read it again after each render here (the effect below reads it at once when it starts);
  // `read` sets the view only when it changed, so this never draws twice for nothing.
  const readRef = useRef<(() => void) | null>(null);
  useLayoutEffect(() => {
    readRef.current?.();
  });

  useLayoutEffect(() => {
    if (!active) return undefined;
    const root = rootRef?.current ?? scrollRef?.current ?? null;
    const scroller = scrollRef?.current ?? findScrollContainer(root);
    scrollerRef.current = scroller;
    if (!scroller) return undefined;

    const read = () => {
      const origin = root && root !== scroller ? offsetTopInScroller(root, scroller) : 0;
      const top = Math.max(0, scroller.scrollTop - origin);
      const height = scroller.clientHeight > 0 ? scroller.clientHeight : initialViewportHeight;
      const width = Math.round((root ?? scroller).clientWidth);
      if (width !== widthRef.current) widthRef.current = width;
      setView((prev) => (prev.top === top && prev.height === height && prev.width === width ? prev : { top, height, width }));
    };

    read();
    readRef.current = read;
    scroller.addEventListener('scroll', read, { passive: true });
    let resize: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      resize = new ResizeObserver(read);
      resize.observe(scroller);
      if (root && root !== scroller) {
        resize.observe(root);
        // The scroller's content between it and the list: one of these changes size when something above the list does,
        // even when this list does not draw again.
        for (let el = root.parentElement; el && el !== scroller; el = el.parentElement) resize.observe(el);
      }
    }
    return () => {
      readRef.current = null;
      scroller.removeEventListener('scroll', read);
      resize?.disconnect();
    };
  }, [active, scrollRef, rootRef, initialViewportHeight]);

  const win = useMemo(
    () => computeListWindow({
      items,
      getKey,
      estimateHeight,
      heights,
      width: view.width,
      scrollTop: view.top,
      viewportHeight: view.height,
      overscan,
      threshold,
      enabled,
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `version` invalidates offsets when ResizeObserver measures rows.
    [items, getKey, estimateHeight, heights, view.width, view.top, view.height, overscan, threshold, enabled, version],
  );

  const visibleItems = useMemo(() => {
    const out: { item: T; index: number; key: string }[] = [];
    for (let i = win.start; i < win.end; i++) {
      const item = items[i]!;
      out.push({ item, index: i, key: getKey(item, i) });
    }
    return out;
  }, [items, win.start, win.end, getKey]);

  // Keep latest render values in a ref so `scrollToIndex` has a permanently stable identity
  // and never re-triggers caller effects when scrolling updates `view` or `win.offsets`.
  const latestRef = useRef({
    items,
    getKey,
    estimateHeight,
    offsets: win.offsets,
    viewHeight: view.height,
    rootRef,
    scrollRef,
  });
  latestRef.current = {
    items,
    getKey,
    estimateHeight,
    offsets: win.offsets,
    viewHeight: view.height,
    rootRef,
    scrollRef,
  };

  const scrollToIndex = useCallback((index: number, align: 'nearest' | 'center' = 'nearest') => {
    const latest = latestRef.current;
    const root = latest.rootRef?.current ?? latest.scrollRef?.current ?? null;
    const scroller = latest.scrollRef?.current ?? scrollerRef.current ?? findScrollContainer(root);
    if (!scroller) return;
    const offsets = latest.offsets ?? listOffsets(latest.items, (item, i) => heights.get(latest.getKey(item, i), widthRef.current) ?? latest.estimateHeight(item, i));
    const origin = root && root !== scroller ? offsetTopInScroller(root, scroller) : 0;
    const localScrollTop = Math.max(0, scroller.scrollTop - origin);
    const viewportHeight = scroller.clientHeight > 0 ? scroller.clientHeight : latest.viewHeight;
    const nextLocal = scrollTopForIndex(offsets, index, localScrollTop, viewportHeight, align);
    scroller.scrollTop = origin + nextLocal;
    setView((prev) => (prev.top === nextLocal ? prev : { ...prev, top: nextLocal }));
  }, [heights]);

  return { ...win, visibleItems, observeRow, scrollToIndex };
}
