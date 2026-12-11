import { beforeEach, describe, expect, it } from 'vitest';
import { clearThumbnails, keepThumbnail, keptThumbnail, maximumThumbnailBytes, maximumThumbnails, thumbnailStats } from './thumbnails';

describe('the thumbnails kept', () => {
  beforeEach(() => clearThumbnails());

  it('keep at most the count, the least recently used going first', () => {
    for (let i = 0; i < maximumThumbnails; i += 1) keepThumbnail(`h${i}`, null);
    expect(keptThumbnail('h0')).toBeNull();
    keepThumbnail('new', 'data:x');
    expect(thumbnailStats().entries).toBe(maximumThumbnails);
    expect(keptThumbnail('h0')).toBeNull();
    expect(keptThumbnail('h1')).toBeUndefined();
  });

  it('keep at most the bytes, but always the newest', () => {
    const big = 'x'.repeat(maximumThumbnailBytes / 2 / 3 + 1);
    keepThumbnail('a', big);
    keepThumbnail('b', big);
    keepThumbnail('c', big);
    expect(keptThumbnail('a')).toBeUndefined();
    expect(thumbnailStats().entries).toBe(2);
    expect(thumbnailStats().bytes).toBeLessThanOrEqual(maximumThumbnailBytes);
    const huge = 'y'.repeat(maximumThumbnailBytes);
    keepThumbnail('d', huge);
    expect(thumbnailStats().entries).toBe(1);
    expect(keptThumbnail('d')).toBe(huge);
    keepThumbnail('d', null);
    expect(thumbnailStats().bytes).toBe(0);
  });
});
