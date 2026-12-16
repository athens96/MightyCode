import type { MobileBotReport, MobileBots } from '@/api/types';
import {
  activityOf,
  byActivity,
  clockWords,
  linkName,
  receivedNote,
  reportParts,
  reportPlace,
  resultKind,
} from '@/lib/bot-report-view';
import { parseBots } from '@/lib/bots';
import { applyBots, markBots } from '@/store/bots';

// MC-443: the words are the caller's; a translator that shows its key and values keeps these tests off the locale files.
const t = (key: string, subs?: Readonly<Record<string, string | number>>) => (subs ? `${key}${JSON.stringify(subs)}` : key);

function report(overrides: Partial<MobileBotReport>): MobileBotReport {
  return { id: 'r', handle: '콩이', status: 'report', summary: '', items: [], at: '', read: false, unread: true, repeat: 1, ...overrides };
}

function payload(overrides: Partial<MobileBots> = {}): MobileBots {
  return { protocol: 1, bots: [], reports: [], approvals: [], unread: 0, paused: false, ...overrides };
}

describe('MC-443: the newest activity first', () => {
  it('puts a result counted again on top even when an older computer lists it where it first came', () => {
    const others = Array.from({ length: 50 }, (_, n) => ({
      id: `o${n}`,
      handle: `bot${n}`,
      status: 'report',
      summary: `other ${n}`,
      items: [],
      at: new Date(Date.UTC(2026, 11, 16, 1, n)).toISOString(),
    }));
    // The computer's order (oldest kept first, read newest last) puts the pool's result at the end; its activity is the newest.
    const pool = { id: 'pool', handle: '콩이', status: 'report', summary: '수영장 신청 안내를 찾았어요.', items: [], at: '2026-12-16T02:15:00Z', repeat: 2 };
    const read = parseBots({ reports: [...others.slice().reverse(), pool] });
    expect(read.reports[0]!.id).toBe('pool');
    expect(read.reports[1]!.id).toBe('o49');
    expect(read.reports).toHaveLength(51);
  });

  it('keeps the computer order for equal or unreadable times, the unreadable last', () => {
    const order = byActivity([
      report({ id: 'bad', at: 'nope' }),
      report({ id: 'a', at: '2026-12-16T01:00:00Z' }),
      report({ id: 'b', at: '2026-12-16T01:00:00Z' }),
      report({ id: 'c', at: '2026-12-16T03:00:00Z' }),
      report({ id: 'empty', at: '' }),
    ]).map((r) => r.id);
    expect(order).toEqual(['c', 'a', 'b', 'bad', 'empty']);
    expect(activityOf({ at: '' })).toBeUndefined();
  });

  it('tells a new result from the same one again, apart from unread', () => {
    expect(resultKind(report({ repeat: 1 }))).toBe('new');
    expect(resultKind(report({ repeat: 3, unread: true }))).toBe('same');
  });
});

describe('MC-443: links named by what they are', () => {
  it('opens every web link once, by its title or its site, and never an empty button', () => {
    const parts = reportParts(
      report({
        items: [
          { text: '공지 원문', url: 'https://city.example/pool/notice' },
          { text: 'https://www.city.example/pool/form', url: 'https://www.city.example/pool/form' },
          { text: '같은 공지', url: 'https://city.example/pool/notice' },
          { text: '결과 보고서', onComputer: true },
          { text: '그냥 한 줄' },
          { text: '   ' },
        ],
        eventUrl: 'https://city.example/pool/notice',
      }),
    );
    expect(parts.links).toEqual([
      { name: '공지 원문', url: 'https://city.example/pool/notice' },
      { name: 'city.example', url: 'https://www.city.example/pool/form' },
    ]);
    expect(parts.lines).toEqual([
      { text: '결과 보고서', onComputer: true },
      { text: '그냥 한 줄', onComputer: false },
    ]);
    expect(parts.eventUrl).toBeUndefined();
    expect(reportParts(report({ items: [] }))).toEqual({ links: [], lines: [] });
    expect(reportParts(report({ eventUrl: 'https://gh.example/e/1' })).eventUrl).toBe('https://gh.example/e/1');
  });

  it('cuts a long name and reads a site behind a login part', () => {
    expect(Array.from(linkName({ text: '가'.repeat(80), url: 'https://x.example' }))).toHaveLength(40);
    expect(linkName({ text: '', url: 'https://me@docs.example:8443/a' })).toBe('docs.example');
  });

  it('reads a computer-only item from the host and opens nothing for it', () => {
    const read = parseBots({
      reports: [
        {
          id: 'r1',
          handle: '콩이',
          status: 'report',
          summary: 's',
          at: '2026-12-16T01:15:00Z',
          items: [{ text: '결과 보고서', onComputer: true }, { text: '원문', url: 'https://city.example/n', onComputer: true }],
        },
      ],
    });
    expect(read.reports[0]!.items).toEqual([{ text: '결과 보고서', onComputer: true }, { text: '원문', url: 'https://city.example/n' }]);
  });
});

describe('MC-443: where the rest lives, and when the phone last heard', () => {
  it('points at the bot window the phone can open, says a closed one, and nothing without one', () => {
    const bots = [{ id: 'p1' }];
    expect(reportPlace(report({ pane: 'p1' }), bots)).toBe('open');
    expect(reportPlace(report({ pane: 'p-old' }), bots)).toBe('gone');
    expect(reportPlace(report({}), bots)).toBe('none');
  });

  it('says a time today as a clock and another day with its date', () => {
    const now = new Date(2026, 11, 16, 12, 0).getTime();
    expect(clockWords(new Date(2026, 11, 16, 10, 15).getTime(), now, t)).toBe(
      'bot.time.clock12{"period":"bot.time.am","hour":10,"minute":"15"}',
    );
    expect(clockWords(new Date(2026, 11, 16, 0, 5).getTime(), now, t)).toContain('"hour":12');
    expect(clockWords(new Date(2026, 11, 15, 15, 5).getTime(), now, t)).toMatch(/bot\.time\.pm.*"hour":3/);
    expect(clockWords(new Date(2026, 11, 15, 15, 5).getTime(), now, t)).not.toBe(clockWords(new Date(2026, 11, 16, 15, 5).getTime(), now, t));
  });

  it('says when the last update came only while the computer cannot be reached', () => {
    const now = new Date(2026, 11, 16, 12, 0).getTime();
    const at = new Date(2026, 11, 16, 10, 15).getTime();
    expect(receivedNote(at, false, 'Mac', now, t)).toBeUndefined();
    expect(receivedNote(undefined, true, 'Mac', now, t)).toBeUndefined();
    const note = receivedNote(at, true, 'Mac', now, t)!;
    expect(note.startsWith('phone.bots.received')).toBe(true);
    expect(note).toContain('"host":"Mac"');
    expect(note).toContain('bot.time.am');
  });

  it('stamps each read with when it came and keeps the stamp through a failed read', () => {
    let state = applyBots({}, 'h', payload(), 1, 1_000);
    expect(state.h!.receivedAt).toBe(1_000);
    state = markBots(state, 'h', { loading: false, error: 'offline' });
    expect(state.h).toMatchObject({ receivedAt: 1_000, error: 'offline' });
    state = applyBots(state, 'h', payload(), 2, 2_000);
    expect(state.h).toMatchObject({ receivedAt: 2_000 });
    expect(state.h!.error).toBeUndefined();
    // An older answer does not move the stamp.
    expect(applyBots(state, 'h', payload(), 1, 3_000)).toBe(state);
  });
});
