import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { DiskCleanup } from './DiskCleanup';
import { age, formatBytes, goesWithParent, initialChoice, losesWork, toRemove, type CleanupRow } from './diskCleanupRules';

const row = (id: string, extra: Partial<CleanupRow> = {}): CleanupRow => ({
  id, kind: id.startsWith('cache:') ? 'cache' : 'child', title: id, detail: '', path: '/root/' + id, bytes: 1_000,
  lastUsed: null, uncommitted: false, unmerged: false, busy: false, pinned: false, selected: true, parent: null, ...extra,
});

describe('디스크 정리 창 (GitHub #101)', () => {
  it('says sizes in decimal units as the volume does', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(999)).toBe('999 B');
    expect(formatBytes(12_345_678_901)).toBe('12.3 GB');
    expect(formatBytes(512_000_000)).toBe('512 MB');
    expect(formatBytes(150_000_000_000)).toBe('150 GB');
  });

  it('says how long ago a row was used', () => {
    const now = 10 * 24 * 60 * 60_000;
    expect(age(null, now)).toBeNull();
    expect(age(now - 10_000, now)).toEqual({ key: 'diskCleanup.age.now', count: 0 });
    expect(age(now - 5 * 60_000, now)).toEqual({ key: 'diskCleanup.age.minutes', count: 5 });
    expect(age(now - 3 * 60 * 60_000, now)).toEqual({ key: 'diskCleanup.age.hours', count: 3 });
    expect(age(now - 4 * 24 * 60 * 60_000, now)).toEqual({ key: 'diskCleanup.age.days', count: 4 });
  });

  it('removes what is chosen, never a pinned or busy row, and a worktree takes its caches', () => {
    const rows = [
      row('wt:a'), row('wt:b', { pinned: true }), row('wt:c', { uncommitted: true, selected: false }),
      row('cache:a/target', { parent: 'wt:a' }), row('cache:d/target', { busy: true }), row('cache:e/node_modules'),
    ];
    expect([...initialChoice(rows)]).toEqual(['wt:a', 'cache:a/target', 'cache:e/node_modules']);
    const chosen = new Set(['wt:a', 'wt:b', 'cache:a/target', 'cache:d/target', 'cache:e/node_modules']);
    expect(toRemove(rows, chosen).map((r) => r.id)).toEqual(['wt:a', 'cache:e/node_modules']);
    expect(goesWithParent(rows[3]!, chosen)).toBe(true);
    expect(losesWork(toRemove(rows, chosen))).toBe(false);
    expect(losesWork(toRemove(rows, new Set(['wt:c'])))).toBe(true);
  });

  it('loads its rows from the host before it shows them', () => {
    const services = {
      bridge: { call: () => new Promise(() => {}) },
      store: { dispatch: () => {} },
      t: translator([en as Record<string, string>]),
    } as unknown as AppServices;
    const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services },
      createElement(DiskCleanup, { id: 1, dialog: { type: 'diskCleanup', title: 'Free up disk space' }, answer: () => {} })));
    expect(html).toContain('Free up disk space');
    expect(html).toContain('dialog-loading');
    expect(html).toContain('Clean up');
  });
});
