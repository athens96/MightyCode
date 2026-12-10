import { afterEach, describe, expect, it } from 'vitest';
import { CODE_THEME, highlightCache, highlightCacheKey } from '../conversation/codeHighlight';
import { clearMarkdownCache, markdown, markdownCacheMaxBytes, markdownCacheStats } from '../conversation/markdown';
import { ObjectUrlRegistry, isObjectUrl, paneObjectUrls, revokeObjectUrl, trackPaneObjectUrl } from './viewer';
import { pruneClosedPaneResources, releasePaneResources, watchStorePaneCleanup, type PaneStoreLike } from './paneCleanup';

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

  it('caches a single most-recent oversized Markdown document without re-parsing on repeat calls (r1 finding #10)', () => {
    clearMarkdownCache();
    // > 1.1M chars -> > 4.4 MiB tracked footprint (exceeds 4 MiB LRU cap).
    const huge = '# Huge\n\n' + 'a'.repeat(1_100_000);
    const first = markdown(huge);
    const second = markdown(huge);
    expect(second).toBe(first);
    expect(markdownCacheStats().bytes).toBeLessThanOrEqual(markdownCacheMaxBytes);

    clearMarkdownCache();
    const third = markdown(huge);
    expect(third).not.toBe(first);
  });

  it('watchStorePaneCleanup deduplicates across mounted views and prunes on ID set replacement even when length stays equal (r1 finding #9)', () => {
    const listeners = new Set<() => void>();
    let sessions: { id: string }[] = [{ id: 'pane-a' }, { id: 'pane-b' }];
    const store: PaneStoreLike = {
      getState: () => ({ snapshot: { sessions } }),
      subscribe(fn) {
        listeners.add(fn);
        return () => listeners.delete(fn);
      },
    };
    const prunedCalls: string[][] = [];
    const unwatch1 = watchStorePaneCleanup(store, (live) => prunedCalls.push([...live].sort()));
    const unwatch2 = watchStorePaneCleanup(store, (live) => prunedCalls.push([...live].sort()));
    expect(listeners.size).toBe(1);

    // Replace pane-a with pane-c in the same update (sessions.length stays 2!).
    sessions = [{ id: 'pane-b' }, { id: 'pane-c' }];
    for (const fn of listeners) fn();
    expect(prunedCalls).toEqual([['pane-b', 'pane-c']]);

    // No-op push with same IDs triggers nothing.
    for (const fn of listeners) fn();
    expect(prunedCalls).toHaveLength(1);

    // Unwatching one keeps the shared listener alive until the last watcher unmounts.
    unwatch1();
    expect(listeners.size).toBe(1);
    unwatch2();
    expect(listeners.size).toBe(0);
  });
});
