import { describe, expect, it } from 'vitest';
import { HeightCache } from './virtual';
import { VIRTUAL_LIST_THRESHOLD, computeListWindow, listOffsets, scrollTopForIndex } from './virtualList';

describe('virtualList windowing (MC-303)', () => {
  const items = Array.from({ length: 1000 }, (_, i) => ({ id: 'row-' + i, height: 40 }));

  it('does not window lists at or below the 50-row threshold', () => {
    const small = items.slice(0, VIRTUAL_LIST_THRESHOLD);
    const win = computeListWindow({
      items: small,
      getKey: (item) => item.id,
      estimateHeight: (item) => item.height,
      scrollTop: 0,
      viewportHeight: 400,
    });
    expect(win.windowed).toBe(false);
    expect(win.start).toBe(0);
    expect(win.end).toBe(VIRTUAL_LIST_THRESHOLD);
    expect(win.topPad).toBe(0);
    expect(win.bottomPad).toBe(0);
  });

  it('windows a 1000-row list to only visible rows plus overscan and maintains exact total height', () => {
    const heights = new HeightCache();
    const winTop = computeListWindow({
      items,
      getKey: (item) => item.id,
      estimateHeight: (item) => item.height,
      heights,
      width: 300,
      scrollTop: 0,
      viewportHeight: 600,
      overscan: 200,
    });
    expect(winTop.windowed).toBe(true);
    expect(winTop.totalHeight).toBe(40_000);
    expect(winTop.start).toBe(0);
    // 600 viewport + 200 overscan = 800px / 40px = 20 rows
    expect(winTop.end).toBe(20);
    expect(winTop.topPad).toBe(0);
    expect(winTop.bottomPad).toBe(40_000 - 20 * 40);

    const winMid = computeListWindow({
      items,
      getKey: (item) => item.id,
      estimateHeight: (item) => item.height,
      heights,
      width: 300,
      scrollTop: 20_000,
      viewportHeight: 600,
      overscan: 200,
    });
    expect(winMid.start).toBe(495);
    expect(winMid.end).toBe(520);
    expect(winMid.topPad).toBe(495 * 40);
    expect(winMid.bottomPad).toBe(40_000 - 520 * 40);
  });

  it('computes scrollTopForIndex for nearest and center alignment', () => {
    const offsets = listOffsets(items.slice(0, 100), () => 40);
    // Already visible -> unchanged
    expect(scrollTopForIndex(offsets, 5, 100, 400, 'nearest')).toBe(100);
    // Above viewport -> aligns top
    expect(scrollTopForIndex(offsets, 1, 200, 400, 'nearest')).toBe(40);
    // Below viewport -> aligns bottom
    expect(scrollTopForIndex(offsets, 30, 0, 400, 'nearest')).toBe(31 * 40 - 400);
    // Center alignment
    expect(scrollTopForIndex(offsets, 50, 0, 400, 'center')).toBe(50 * 40 - (400 - 40) / 2);
  });
});
