// Hook-level regression tests for useVirtualList scroll stability (MC-303 review finding #1)
// and streaming code highlight retention + max-wait throttling (finding #3).
import { afterEach, describe, expect, it, vi } from 'vitest';

interface HookState {
  slots: unknown[];
  cursor: number;
  effects: { slot: number; fn: () => void | (() => void); deps: unknown[] | undefined }[];
  cleanups: Map<number, () => void>;
}

let activeHookState: HookState | null = null;
let onStateUpdate: (() => void) | null = null;

function depsEqual(a: unknown[] | undefined, b: unknown[] | undefined): boolean {
  if (!a || !b || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (!Object.is(a[i], b[i])) return false;
  }
  return true;
}

vi.mock('react', async () => {
  const actual = await vi.importActual<typeof import('react')>('react');
  return {
    ...actual,
    useState<T>(init: T | (() => T)) {
      const h = activeHookState!;
      const idx = h.cursor++;
      if (!(idx in h.slots)) {
        h.slots[idx] = typeof init === 'function' ? (init as () => T)() : init;
      }
      const setState = (next: T | ((prev: T) => T)) => {
        const prev = h.slots[idx] as T;
        const value = typeof next === 'function' ? (next as (p: T) => T)(prev) : next;
        if (!Object.is(prev, value)) {
          h.slots[idx] = value;
          onStateUpdate?.();
        }
      };
      return [h.slots[idx] as T, setState] as const;
    },
    useRef<T>(init: T) {
      const h = activeHookState!;
      const idx = h.cursor++;
      if (!(idx in h.slots)) h.slots[idx] = { current: init };
      return h.slots[idx] as { current: T };
    },
    useMemo<T>(factory: () => T, deps: unknown[] | undefined) {
      const h = activeHookState!;
      const idx = h.cursor++;
      const prev = h.slots[idx] as { value: T; deps: unknown[] | undefined } | undefined;
      if (prev && depsEqual(prev.deps, deps)) return prev.value;
      const value = factory();
      h.slots[idx] = { value, deps };
      return value;
    },
    useCallback<T extends (...args: never[]) => unknown>(fn: T, deps: unknown[] | undefined): T {
      const h = activeHookState!;
      const idx = h.cursor++;
      const prev = h.slots[idx] as { fn: T; deps: unknown[] | undefined } | undefined;
      if (prev && depsEqual(prev.deps, deps)) return prev.fn;
      h.slots[idx] = { fn, deps };
      return fn;
    },
    useEffect(fn: () => void | (() => void), deps?: unknown[]) {
      const h = activeHookState!;
      const idx = h.cursor++;
      const prev = h.slots[idx] as { deps: unknown[] | undefined } | undefined;
      if (!prev || !depsEqual(prev.deps, deps)) {
        h.slots[idx] = { deps };
        h.effects.push({ slot: idx, fn, deps });
      }
    },
    useLayoutEffect(fn: () => void | (() => void), deps?: unknown[]) {
      const h = activeHookState!;
      const idx = h.cursor++;
      const prev = h.slots[idx] as { deps: unknown[] | undefined } | undefined;
      if (!prev || !depsEqual(prev.deps, deps)) {
        h.slots[idx] = { deps };
        h.effects.push({ slot: idx, fn, deps });
      }
    },
  };
});

import { useEffect, useRef } from 'react';
import {
  CODE_THEME,
  highlightCache,
  setHighlightWorkerFactoryForTests,
  type HighlightWorkerLike,
  type HighlightWorkerRequest,
  type HighlightWorkerResponse,
} from './codeHighlight';
import { useCodeLines } from './EditorCode';
import { useVirtualList } from './virtualList';

function mountHook<P, R>(hook: (props: P) => R, initialProps: P) {
  const state: HookState = { slots: [], cursor: 0, effects: [], cleanups: new Map() };
  let currentProps = initialProps;
  let lastResult!: R;
  let rendering = false;
  let dirty = false;

  const render = () => {
    if (rendering) {
      dirty = true;
      return;
    }
    rendering = true;
    try {
      do {
        dirty = false;
        activeHookState = state;
        onStateUpdate = () => {
          if (rendering) dirty = true;
          else render();
        };
        state.cursor = 0;
        state.effects = [];
        lastResult = hook(currentProps);
        const queued = state.effects;
        state.effects = [];
        for (const eff of queued) {
          state.cleanups.get(eff.slot)?.();
          state.cleanups.delete(eff.slot);
          const cleanup = eff.fn();
          if (typeof cleanup === 'function') state.cleanups.set(eff.slot, cleanup);
        }
      } while (dirty);
    } finally {
      rendering = false;
      activeHookState = null;
    }
  };

  render();
  return {
    get current() { return lastResult; },
    rerender(nextProps: P) { currentProps = nextProps; render(); },
    unmount() {
      for (const cleanup of state.cleanups.values()) cleanup();
      state.cleanups.clear();
    },
  };
}

describe('useVirtualList scroll stability (MC-303 r1 finding #1)', () => {
  it('keeps scrollToIndex identity stable across scroll events and does not snap scrollTop back', () => {
    const scrollListeners: (() => void)[] = [];
    const mockScroller = {
      scrollTop: 0,
      clientHeight: 300,
      clientWidth: 280,
      addEventListener(type: string, fn: () => void) {
        if (type === 'scroll') scrollListeners.push(fn);
      },
      removeEventListener(type: string, fn: () => void) {
        const idx = scrollListeners.indexOf(fn);
        if (idx >= 0) scrollListeners.splice(idx, 1);
      },
      getBoundingClientRect: () => ({ top: 0 }),
    } as unknown as HTMLElement;

    const makeItems = (count: number) => Array.from({ length: count }, (_, i) => ({ id: 'file-' + i }));
    const initialItems = makeItems(200);
    let scrollEffectRuns = 0;

    const harness = mountHook(
      ({ items, selectedId }: { items: { id: string }[]; selectedId: string | null }) => {
        const scrollRef = useRef<HTMLElement | null>(mockScroller);
        const list = useVirtualList({
          items,
          getKey: (item) => item.id,
          estimateHeight: () => 30,
          scrollRef,
        });
        const itemsRef = useRef(items);
        itemsRef.current = items;
        const windowedRef = useRef(list.windowed);
        windowedRef.current = list.windowed;
        const lastSelectedRef = useRef<string | null>(null);
        useEffect(() => {
          if (selectedId === lastSelectedRef.current) return;
          lastSelectedRef.current = selectedId;
          scrollEffectRuns += 1;
          if (!windowedRef.current || !selectedId) return;
          const idx = itemsRef.current.findIndex((item) => item.id === selectedId);
          if (idx >= 0) list.scrollToIndex(idx, 'nearest');
        }, [selectedId, list.scrollToIndex]);
        return list;
      },
      { items: initialItems, selectedId: 'file-0' },
    );

    const scrollToIndexBefore = harness.current.scrollToIndex;
    expect(harness.current.windowed).toBe(true);
    expect(scrollEffectRuns).toBe(1);

    // Simulate user scrolling down to 1800px; must NOT change scrollToIndex identity or snap scrollTop back to 0.
    mockScroller.scrollTop = 1800;
    for (const listener of scrollListeners) listener();
    expect(harness.current.scrollToIndex).toBe(scrollToIndexBefore);
    expect(mockScroller.scrollTop).toBe(1800);
    expect(scrollEffectRuns).toBe(1);
    expect(harness.current.start).toBeGreaterThan(20);

    // A fresh items array (e.g. host push) with the same selectedId must NOT reset scrollTop.
    harness.rerender({ items: makeItems(200), selectedId: 'file-0' });
    expect(harness.current.scrollToIndex).toBe(scrollToIndexBefore);
    expect(mockScroller.scrollTop).toBe(1800);
    expect(scrollEffectRuns).toBe(1);

    // Changing selectedId DOES scroll to the newly selected item.
    harness.rerender({ items: makeItems(200), selectedId: 'file-150' });
    expect(scrollEffectRuns).toBe(2);
    expect(mockScroller.scrollTop).toBe(151 * 30 - 300);

    harness.unmount();
  });
});

describe('useCodeLines streaming prefix retention & max-wait throttle (MC-303 r1 finding #3)', () => {
  afterEach(() => {
    vi.useRealTimers();
    setHighlightWorkerFactoryForTests(null);
    highlightCache.clear();
  });

  it('retains previous highlighted prefix without flickering to plain text and throttles at least every 120ms during continuous streaming', async () => {
    vi.useFakeTimers();
    const posted: HighlightWorkerRequest[] = [];
    const listeners: ((event: MessageEvent<HighlightWorkerResponse>) => void)[] = [];
    const mockWorker: HighlightWorkerLike = {
      postMessage(msg) {
        posted.push(msg);
        const colored = msg.code.split('\n').map((line) => [{ text: line, color: '#61afef' }]);
        queueMicrotask(() => {
          for (const listener of listeners) {
            listener({ data: { id: msg.id, lines: colored } } as MessageEvent<HighlightWorkerResponse>);
          }
        });
      },
      addEventListener(type, listener) {
        if (type === 'message') listeners.push(listener as (event: MessageEvent<HighlightWorkerResponse>) => void);
      },
      terminate() {},
    };
    setHighlightWorkerFactoryForTests(() => mockWorker);

    const harness = mountHook(
      ({ code }: { code: string }) => useCodeLines(code, 'typescript', 'pane-stream'),
      { code: 'const a = 1;' },
    );

    // Flush initial immediate worker highlight.
    await vi.advanceTimersByTimeAsync(0);
    expect(posted).toHaveLength(1);
    expect(harness.current[0]?.[0]?.color).toBe('#61afef');

    // Stream chunks every 30ms for 180ms (6 chunks) — faster than 120ms!
    let text = 'const a = 1;';
    for (let i = 1; i <= 6; i++) {
      await vi.advanceTimersByTimeAsync(30);
      text += `\nconst v${i} = ${i};`;
      harness.rerender({ code: text });
      // Immediately after a new chunk arrives, the already-coloured prefix line MUST still have its colour (no flicker to plain!).
      expect(harness.current[0]?.[0]?.color).toBe('#61afef');
      expect(harness.current.map((line) => line.map((r) => r.text).join('')).join('\n')).toBe(text);
    }

    // By 180ms of continuous streaming, max-wait throttle MUST have fired at least once during the stream (at t=120ms)!
    expect(posted.length).toBeGreaterThanOrEqual(2);

    // Advance past final trailing throttle window so the final chunk highlights too.
    await vi.advanceTimersByTimeAsync(150);
    expect(posted[posted.length - 1]?.code).toBe(text);
    expect(harness.current[harness.current.length - 1]?.[0]?.color).toBe('#61afef');

    harness.unmount();
    expect(highlightCache.size).toBeGreaterThanOrEqual(1);
    expect(CODE_THEME).toBe('pierre-dark');
  });
});
