// MC-227: mobile parses usage-limit loop fields and formats pause reason with reset time.
import { parseLoop, pauseReasonWords } from '@/lib/loops';

const t = ((key: string, params?: Record<string, string | number>) =>
  params?.reset ? `${key}:${params.reset}` : key) as never;

describe('MC-227: loop usage-limit pause on mobile', () => {
  it('parses usageLimitFallback, limitResetsAt, switchedFromProvider and formats reset time', () => {
    const loop = parseLoop({
      id: 'loop-limit',
      paneId: 'pane-1',
      workspaceId: 'ws-1',
      title: 'Fix tests',
      goal: 'Fix tests',
      state: 'paused',
      pauseReason: 'usageLimit',
      usageLimitFallback: 'auto',
      limitResetsAt: '5:00 PM',
      switchedFromProvider: 'claude',
      criteria: [],
    });
    expect(loop).toBeDefined();
    expect(loop!.usageLimitFallback).toBe('auto');
    expect(loop!.limitResetsAt).toBe('5:00 PM');
    expect(loop!.switchedFromProvider).toBe('claude');
    expect(pauseReasonWords(loop!, t)).toBe('loop.ui.pause.usageLimitWithReset:5:00 PM');

    const withoutReset = parseLoop({
      id: 'loop-limit-2',
      paneId: 'pane-1',
      workspaceId: 'ws-1',
      goal: 'Fix tests',
      state: 'paused',
      pauseReason: 'usageLimit',
      criteria: [],
    });
    expect(pauseReasonWords(withoutReset!, t)).toBe('loop.ui.pause.usageLimit');
  });
});
