import { createClient, type RelayChannel } from '@/api/client';
import type { MobileOnceDraft, MobileOnceRequest } from '@/api/types';
import { askFill, canStartOnce, chatGaps, fixPrompt, onceLines, onceOpen, takeFill } from '@/lib/bot-once';
import { parseBots } from '@/lib/bots';
import { t } from '@/lib/i18n';

/** MC-492: a bot's one-time requests on the phone, as the desktop's cards say them and act on them. */
describe('one-time requests on the phone (MC-492)', () => {
  const home = (extra: Record<string, unknown>) =>
    parseBots({ bots: [{ id: 'p1', handle: 'kong', home: { recent: [], metrics: [], ...extra } }] }).bots[0]!.home!;

  const draft = (over: Partial<MobileOnceDraft> = {}): MobileOnceDraft => ({
    id: 'd1',
    summary: 'Until Fri 12/18, 6 PM, check swim.example.com for new posts',
    facts: [],
    gaps: [],
    warnings: [],
    blocked: false,
    looking: false,
    ...over,
  });

  const request = (over: Partial<MobileOnceRequest> = {}): MobileOnceRequest => ({
    key: 'w:app:t:once-1',
    status: 'watching',
    place: 'swim.example.com',
    what: 'new posts',
    untilWords: 'Fri 12/18, 6 PM',
    ...over,
  });

  it('reads the draft and the requests a newer computer sends, and nothing from an older one', () => {
    const read = home({
      onceDraft: {
        id: 'd1',
        handle: 'kong',
        summary: 'S',
        facts: ['Ends: Fri', 7],
        gaps: [{ kind: 'confirmUntil', ask: 'Until Fri?', proposed: '2026-12-18 18:00' }, { kind: 'mystery', ask: 'x' }],
        warnings: ['May be late'],
        blocked: false,
        looking: true,
        url: 'https://swim.example.com',
      },
      once: [
        {
          id: 'r1', key: 'k1', status: 'met', place: 'swim', what: 'posts', untilWords: 'Fri', pane: 'p1', chatAlive: true,
          result: { title: 'Sign-up open', url: 'https://swim.example.com/1', to: 'chat', source: 'web', at: 'x', hash: 'h' },
        },
        { id: 'r2', key: 'k2', status: 'watching', place: 'swim', what: 'posts', untilWords: 'Fri', pane: 'gone', chatAlive: false,
          result: { title: 'bad', url: 'file:///etc/passwd', to: 'reports' } },
        { key: 'k3', status: 'someday' },
        null,
      ],
    });
    expect(read.onceDraft).toEqual({
      id: 'd1', summary: 'S', facts: ['Ends: Fri'], gaps: [{ kind: 'confirmUntil', ask: 'Until Fri?', proposed: '2026-12-18 18:00' }],
      warnings: ['May be late'], blocked: false, looking: true,
    });
    expect(read.once?.map((card) => card.key)).toEqual(['k1', 'k2']);
    expect(read.once?.[0]).toMatchObject({ pane: 'p1', result: { title: 'Sign-up open', url: 'https://swim.example.com/1', to: 'chat' } });
    expect(read.once?.[1]?.pane).toBeUndefined();
    expect(read.once?.[1]?.result).toEqual({ title: 'bad', to: 'reports' });
    const older = home({});
    expect(older.once).toBeUndefined();
    expect(older.onceDraft).toBeUndefined();
  });

  it('starts only what the card can start: the address checked, nothing left for the chat, the end confirmed', () => {
    expect(canStartOnce(draft(), false)).toBe(true);
    expect(canStartOnce(draft({ looking: true }), false)).toBe(false);
    expect(canStartOnce(draft({ blocked: true }), false)).toBe(false);
    const vague = draft({ gaps: [{ kind: 'confirmUntil', ask: 'Until Fri?', proposed: '2026-12-18 18:00' }] });
    expect(canStartOnce(vague, false)).toBe(false);
    expect(canStartOnce(vague, true)).toBe(true);
    const open = draft({ gaps: [{ kind: 'url', ask: 'Which address?' }, { kind: 'confirmUntil', ask: 'Until?' }] });
    expect(chatGaps(open).map((gap) => gap.kind)).toEqual(['url']);
    expect(canStartOnce(open, true)).toBe(false);
  });

  it('says a request in the desktop words, and only a waiting one can be cancelled', () => {
    const when = (at: string) => `@${at}`;
    const watching = onceLines(request({ lastCheck: 'L', nextCheck: 'N' }), t, when);
    expect(watching).toEqual([
      t('botOnce.wait.watching', { place: 'swim.example.com', what: 'new posts' }),
      t('botOnce.wait.checked', { last: '@L', next: '@N' }),
      t('botOnce.wait.until', { until: 'Fri 12/18, 6 PM' }),
    ]);
    expect(watching.some((line) => line.startsWith('botOnce.'))).toBe(false);
    expect(onceLines(request({ status: 'unreachable', why: 'HTTP 500', nextCheck: 'N' }), t, when)[1]).toBe(
      t('botOnce.wait.unreachable', { why: 'HTTP 500' }),
    );
    expect(onceLines(request({ status: 'paused', nextCheck: 'N' }), t, when)).toEqual([
      t('botOnce.wait.paused', { place: 'swim.example.com', what: 'new posts' }),
      t('botOnce.wait.until', { until: 'Fri 12/18, 6 PM' }),
    ]);
    expect(onceLines(request({ status: 'met', result: { title: 'Open', to: 'reports' } }), t, when)).toEqual([
      t('botOnce.wait.met', { title: 'Open' }),
      t('botOnce.wait.toReports'),
    ]);
    expect(onceLines(request({ status: 'cancelled' }), t, when)).toEqual([t('botOnce.wait.cancelledNote')]);
    expect(['watching', 'unreachable', 'paused'].every((status) => onceOpen({ status } as MobileOnceRequest))).toBe(true);
    expect(['met', 'cancelled', 'expired'].some((status) => onceOpen({ status } as MobileOnceRequest))).toBe(false);
  });

  it('fixes in the chat: the words wait for that chat once', () => {
    const words = fixPrompt(draft(), t);
    expect(words).toContain('swim.example.com');
    askFill('p1', words);
    expect(takeFill('p2')).toBeUndefined();
    expect(takeFill('p1')).toBe(words);
    expect(takeFill('p1')).toBeUndefined();
  });

  it('marks a start the budget held so the screen offers the usage', () => {
    const runs = home({
      recent: [
        { name: 'A', state: 'skipped', word: 'x', at: '2026-12-17T00:00:00Z', times: 1, phase: 'startFailed', budget: true },
        { name: 'B', state: 'skipped', word: 'x', at: '2026-12-16T00:00:00Z', times: 1, phase: 'startFailed' },
      ],
    }).recent;
    expect(runs.map((run) => run.budget)).toEqual([true, undefined]);
  });

  it('sends only what the card names', async () => {
    const calls: { path: string; body?: unknown }[] = [];
    const channel: RelayChannel = {
      request: (_method, path, body) => {
        calls.push({ path, body });
        return Promise.resolve({ status: 200, body: { protocol: 1, ok: true } });
      },
      onNotify: () => () => undefined,
    };
    const client = createClient(channel);
    await client.botOnce('콩', { verb: 'once-start', id: 'd1', confirmUntil: true });
    await client.botOnce('kong', { verb: 'once-dismiss', id: 'd1' });
    await client.botOnce('kong', { verb: 'once-cancel', key: 'w:app:t:once-1' });
    expect(calls).toEqual([
      { path: `/m1/bots/${encodeURIComponent('콩')}/once-start`, body: { id: 'd1', confirmUntil: true } },
      { path: '/m1/bots/kong/once-dismiss', body: { id: 'd1' } },
      { path: '/m1/bots/kong/once-cancel', body: { key: 'w:app:t:once-1' } },
    ]);
  });
});
