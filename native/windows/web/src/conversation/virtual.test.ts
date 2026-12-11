import { describe, expect, it } from 'vitest';
import type { LogEntry } from '../store/models';
import { AnchorKeeper, HeightCache, anchorAt, anchoredTop, estimateHeight, followsAfterScroll, layout, nearBottom, nearTop, visibleRange } from './virtual';

const entry = (id: string, text = 'x'): LogEntry => ({ id, kind: 'assistant', text, timestamp: '' });
const entries = (count: number) => Array.from({ length: count }, (_, index) => entry('e' + index));

describe('layout / visibleRange', () => {
  it('adds the heights up', () => {
    expect(Array.from(layout(entries(3), () => 10))).toEqual([0, 10, 20, 30]);
  });

  it('draws only what meets the viewport and its overscan', () => {
    const offsets = layout(entries(5000), () => 100);
    expect(visibleRange(offsets, 0, 500, 0)).toEqual([0, 5]);
    expect(visibleRange(offsets, 1050, 500, 0)).toEqual([10, 16]);
    expect(visibleRange(offsets, 1000, 500, 200)).toEqual([8, 17]);
  });

  it('clamps a scroll past the end to the last screen', () => {
    const offsets = layout(entries(100), () => 100);
    expect(visibleRange(offsets, Number.MAX_SAFE_INTEGER, 500, 0)).toEqual([95, 100]);
  });

  it('draws at least one entry, none for an empty list', () => {
    expect(visibleRange(layout([entry('a')], () => 5000), 2000, 100, 0)).toEqual([0, 1]);
    expect(visibleRange(layout([], () => 1), 0, 100)).toEqual([0, 0]);
  });
});

describe('HeightCache', () => {
  it('keeps heights per width and tells when one changed', () => {
    const cache = new HeightCache();
    expect(cache.set('a', 300, 40)).toBe(true);
    expect(cache.set('a', 300, 40)).toBe(false);
    expect(cache.get('a', 300)).toBe(40);
    expect(cache.get('a', 500)).toBeUndefined();
  });

  it('forgets the oldest width past four', () => {
    const cache = new HeightCache();
    for (const width of [1, 2, 3, 4, 5]) cache.set('a', width, width);
    expect(cache.get('a', 1)).toBeUndefined();
    expect(cache.get('a', 5)).toBe(5);
  });
});

describe('estimateHeight / nearBottom', () => {
  it('grows with the text', () => {
    expect(estimateHeight(entry('a', 'x'.repeat(900)))).toBeGreaterThan(estimateHeight(entry('b', 'x')));
  });

  it('follows within 32 px of the bottom', () => {
    expect(nearBottom(1000, 668, 300)).toBe(true);
    expect(nearBottom(1000, 667, 300)).toBe(false);
  });
});

describe('followsAfterScroll', () => {
  it('ends the following on the reader\'s first move up, inside the slack too', () => {
    // At the end of 1000 in a 300 view (top 700): four units up is still within the slack, and the reader's.
    expect(followsAfterScroll({ top: 700, height: 1000 }, 1000, 696, 300)).toBe(false);
    expect(followsAfterScroll({ top: 696, height: 1000 }, 1000, 640, 300)).toBe(false);
    // The first look, a stay, and a move down to within the slack follow.
    expect(followsAfterScroll(null, 1000, 690, 300)).toBe(true);
    expect(followsAfterScroll({ top: 690, height: 1000 }, 1000, 690, 300)).toBe(true);
    expect(followsAfterScroll({ top: 640, height: 1000 }, 1000, 680, 300)).toBe(true);
    // A move down that ends further from the end than the slack does not.
    expect(followsAfterScroll({ top: 400, height: 1000 }, 1000, 500, 300)).toBe(false);
  });
  it('does not take a shrinking content or a bounce back from past the end for the reader', () => {
    // The content lost 100 and the view was put back with it: still at the end, still following.
    expect(followsAfterScroll({ top: 700, height: 1000 }, 900, 600, 300)).toBe(true);
    // Drawn past the end and let go: the view comes back to the end from beyond it.
    expect(followsAfterScroll({ top: 720, height: 1000 }, 1000, 705, 300)).toBe(true);
    expect(followsAfterScroll({ top: 705, height: 1000 }, 1000, 700, 300)).toBe(true);
    // New lines made it longer while it stood at its end: the next look still follows.
    expect(followsAfterScroll({ top: 700, height: 1000 }, 1020, 700, 300)).toBe(true);
  });
});

describe('the scroll anchor of a log window (MC-329)', () => {
  it('keeps the entry on screen in place when older entries come before it', () => {
    const window = entries(10).slice(5);
    const before = layout(window, () => 100);
    // Scrolled to the middle of e6, under the 36 px older row.
    const mark = anchorAt(window, before, 36, 36 + 150)!;
    expect(mark).toEqual({ id: 'e6', offset: -50 });
    // Five older entries came, and the row stays (more are left).
    const grown = entries(10);
    const after = layout(grown, (entry) => (entry.id < 'e5' ? 80 : 100));
    expect(anchoredTop(mark, grown, after, 36)).toBe(36 + 400 + 100 + 50);
    // The whole log now: the row goes too.
    expect(anchoredTop(mark, grown, after, 0)).toBe(400 + 100 + 50);
  });

  it('keeps it in place when a full window slides, and lets go once the entry itself left', () => {
    const window = entries(6);
    const mark = anchorAt(window, layout(window, () => 50), 0, 120)!;
    expect(mark.id).toBe('e2');
    const slid = [...window.slice(2), entry('n1'), entry('n2')];
    expect(anchoredTop(mark, slid, layout(slid, () => 50), 0)).toBe(20);
    expect(anchoredTop(mark, window.slice(3), layout(window.slice(3), () => 50), 0)).toBeNull();
    expect(anchorAt([], layout([], () => 1), 0, 0)).toBeNull();
  });

  it('asks for older entries within a screen of the top, never from a pane with no height', () => {
    expect(nearTop(0, 600)).toBe(true);
    expect(nearTop(599, 600)).toBe(true);
    expect(nearTop(600, 600)).toBe(false);
    expect(nearTop(0, 0)).toBe(false);
  });
});

describe('the anchor keeper (MC-329)', () => {
  const window = (from: number, to: number) => Array.from({ length: to - from }, (_, index) => entry('e' + String(from + index).padStart(3, '0')));

  it('keeps the reading place when a full window drops its front entry while scrolled up', () => {
    const keeper = new AnchorKeeper(1500);
    let entries = window(0, 120);
    let offsets = layout(entries, () => 50);
    expect(keeper.settle(entries, offsets, 36, 1036, false, 0)).toBeNull();
    keeper.scrolled(entries, offsets, 36, 1036);
    // One entry came and the oldest left: the same content stands 50 px higher.
    entries = window(1, 121);
    offsets = layout(entries, () => 50);
    expect(keeper.settle(entries, offsets, 36, 1036, false, 100)).toBe(986);
    // The new rows measured during the hold: corrected again.
    offsets = layout(entries, (e) => (e.id === 'e001' ? 70 : 50));
    expect(keeper.settle(entries, offsets, 36, 986, false, 200)).toBe(1006);
    // Following the bottom: never moved.
    entries = window(2, 122);
    expect(keeper.settle(entries, layout(entries, () => 50), 36, 1006, true, 300)).toBeNull();
  });

  it('never writes the scroll top on a draw without a layout change, during the hold too', () => {
    const keeper = new AnchorKeeper(1500);
    let entries = window(0, 120);
    const offsets0 = layout(entries, () => 50);
    keeper.settle(entries, offsets0, 36, 1036, false, 0);
    entries = window(1, 121);
    const offsets = layout(entries, () => 50);
    expect(keeper.settle(entries, offsets, 36, 1036, false, 100)).toBe(986);
    // The reader's momentum scroll goes on: each scroll draws again with the same layout, and nothing pulls it back.
    for (const [at, top] of [[150, 900], [180, 820], [210, 700]] as const) {
      keeper.scrolled(entries, offsets, 36, top);
      expect(keeper.settle(entries, offsets, 36, top, false, at)).toBeNull();
    }
    // A later layout change in the hold keeps where the reader went, not where they were.
    const measured = layout(entries, (e) => (e.id === 'e001' ? 80 : 50));
    expect(keeper.settle(entries, measured, 36, 700, false, 400)).toBe(730);
    // After the hold, a layout change leaves the view alone.
    const later = layout(entries, () => 60);
    expect(keeper.settle(entries, later, 36, 730, false, 5000)).toBeNull();
  });
});
