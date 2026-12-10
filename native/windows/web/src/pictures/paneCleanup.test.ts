import { afterEach, describe, expect, it } from 'vitest';
import { CODE_THEME, highlightCache, highlightCacheKey } from '../conversation/codeHighlight';
import { clearMarkdownCache, markdown, markdownCacheMaxBytes, markdownCacheStats } from '../conversation/markdown';
import { ObjectUrlRegistry, isObjectUrl, paneObjectUrls, revokeObjectUrl, trackPaneObjectUrl } from './viewer';
import { pruneClosedPaneResources, releasePaneResources } from './paneCleanup';

describe('pane-close cleanup & memory caps (MC-303)', () => {
  afterEach(() => {
    highlightCache.clear();
    paneObjectUrls.clear();
    clearMarkdownCache();
  });

  it('tracks and revokes blob: object URLs per pane while ignoring data: URLs', () => {
    const revoked: string[] = [];
    const registry = new ObjectUrlRegistry((url) => revoked.push(url));

    expect(isObjectUrl('blob:http://localhost/1')).toBe(true);
    expect(isObjectUrl('data:image/png;base64,AA==')).toBe(false);
    expect(revokeObjectUrl('data:image/png;base64,AA==', (u) => revoked.push(u))).toBe(false);

    expect(registry.track('pane-a', 'data:image/png;base64,AA==')).toBe(false);
    expect(registry.track('pane-a', 'blob:app/a-only')).toBe(true);
    expect(registry.track('pane-a', 'blob:app/shared')).toBe(true);
    expect(registry.track('pane-b', 'blob:app/shared')).toBe(true);
    expect(registry.size).toBe(2);

    // Closing pane-a revokes only its exclusive blob URL; shared URL stays until pane-b closes.
    expect(registry.releasePane('pane-a')).toBe(1);
    expect(revoked).toEqual(['blob:app/a-only']);
    expect(registry.has('blob:app/shared')).toBe(true);

    // Pruning against empty live set revokes pane-b's URL too.
    expect(registry.prunePanes(new Set())).toBe(1);
    expect(revoked).toEqual(['blob:app/a-only', 'blob:app/shared']);
    expect(registry.size).toBe(0);
  });

  it('releasePaneResources and pruneClosedPaneResources drop highlight cache entries and object URLs for closed panes', () => {
    const kA = highlightCacheKey('typescript', CODE_THEME, 'const a = 1;');
    const kB = highlightCacheKey('typescript', CODE_THEME, 'const b = 2;');
    highlightCache.set(kA, [[{ text: 'const a = 1;' }]], 'pane-a');
    highlightCache.set(kB, [[{ text: 'const b = 2;' }]], 'pane-b');
    trackPaneObjectUrl('pane-a', 'blob:mighty/img-a');
    trackPaneObjectUrl('pane-b', 'blob:mighty/img-b');

    const resA = releasePaneResources('pane-a');
    expect(resA.highlights).toBe(1);
    expect(highlightCache.has(kA)).toBe(false);
    expect(highlightCache.has(kB)).toBe(true);
    expect(paneObjectUrls.has('blob:mighty/img-a')).toBe(false);
    expect(paneObjectUrls.has('blob:mighty/img-b')).toBe(true);

    const pruned = pruneClosedPaneResources(new Set(['pane-c']));
    expect(pruned.highlights).toBe(1);
    expect(highlightCache.size).toBe(0);
    expect(paneObjectUrls.size).toBe(0);
  });

  it('enforces the byte cap on the Markdown parse cache', () => {
    clearMarkdownCache();
    // Each ~40 KB source accounts for ~160 KB tracked bytes; 40 distinct documents (~6.4 MB) must evict below 4 MB cap.
    const chunk = 'hello world '.repeat(3500);
    for (let i = 0; i < 40; i++) {
      markdown(`# Doc ${i}\n\n${chunk}`);
    }
    const stats = markdownCacheStats();
    expect(stats.bytes).toBeLessThanOrEqual(markdownCacheMaxBytes);
    expect(stats.entries).toBeLessThan(40);
    expect(stats.entries).toBeGreaterThan(0);
  });
});
