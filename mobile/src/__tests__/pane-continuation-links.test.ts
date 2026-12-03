import { continuationLinks } from '@/lib/pane-marks';
import type { MobileSessionSummary } from '@/api/types';

function makeSession(id: string, title: string, extra?: Partial<MobileSessionSummary>): MobileSessionSummary {
  return {
    id,
    workspaceId: 'ws1',
    title,
    kind: 'claude',
    status: 'idle',
    provider: 'claude',
    model: 'default',
    revision: 0,
    updatedAt: '2026-12-03T00:00:00Z',
    pendingPermissions: 0,
    pendingQuestions: 0,
    queued: 0,
    terminal: false,
    ...extra,
  };
}

describe('MC-225: mobile reciprocal continuation links', () => {
  it('resolves live title and open state for both continuedFrom and latest continuedTo', () => {
    const orig = makeSession('p1', 'Original Live Title', {
      continuedTo: [
        { paneId: 'p-old', title: 'Earlier Hop', provider: 'codex' },
        { paneId: 'p2', title: 'Stale Title', provider: 'gemini' },
      ],
    });
    const next = makeSession('p2', 'Live Next Title', {
      provider: 'gemini',
      continuedFrom: { paneId: 'p1', title: 'Old Original Title', provider: 'claude' },
    });

    const fromOrig = continuationLinks(orig, [orig, next]);
    expect(fromOrig.from).toBeUndefined();
    expect(fromOrig.to).toEqual({ paneId: 'p2', title: 'Live Next Title', open: true });

    const fromNext = continuationLinks(next, [orig, next]);
    expect(fromNext.from).toEqual({ paneId: 'p1', title: 'Original Live Title', open: true });
    expect(fromNext.to).toBeUndefined();

    // When original pane is closed, falls back to stored title with open: false.
    const afterClose = continuationLinks(next, [next]);
    expect(afterClose.from).toEqual({ paneId: 'p1', title: 'Old Original Title', open: false });
  });
});
