import { describe, expect, it } from 'vitest';
import { atWork, botCounts, botKind, botMatches, botState, groupByKind, groupByState, statusLine, watchWords, workspaceItems } from './botTab';
import type { PaneInfo, SidebarBot, SidebarItem } from './types';

const pane = (id: string, extra: Partial<PaneInfo> = {}): PaneInfo => ({
  id, workspaceId: 'w1', title: 'Claude ' + id, help: '', kind: 'claude', provider: 'claude', beta: false, tone: 'idle', word: '', settled: true,
  meta: '', tabMark: false, waiting: 0, dashMeta: '', activityError: false, ...extra,
});
const t = (key: string, subs?: Readonly<Record<string, string | number>>) => key + (subs ? JSON.stringify(subs) : '');

describe('the 봇 tab (MC-68)', () => {
  const a: SidebarBot = { id: 'a', handle: '깜이', workspace: 'Shop', workspaceId: 'w1' };
  const b: SidebarBot = { id: 'b', handle: '콩이', workspace: 'Shop', workspaceId: 'w1', instructed: true };
  const c: SidebarBot = { id: 'c', handle: '보리', folder: '/bots/보리' };
  const d: SidebarBot = { id: 'd', handle: '두부', workspace: 'Shop', workspaceId: 'w1', jobs: 2, nextRun: '2026-11-25T09:00:00+09:00' };
  const e: SidebarBot = { id: 'e', handle: '모모', workspace: 'Shop', workspaceId: 'w1', asleep: true, instructed: true };
  const bots = [a, b, c, d, e];
  const panes = new Map<string, PaneInfo>([
    ['a', pane('a', { tone: 'wait', attention: { kind: 'approval', text: '권한 요청', help: '승인: 권한 요청' } })],
    ['b', pane('b', { tone: 'run', activity: 'PR #12 리뷰 중' })],
    ['c', pane('c')],
    ['d', pane('d')],
    ['e', pane('e')],
  ]);

  it('knows a bot at work: independent, with instructions or with jobs', () => {
    expect(bots.map(atWork)).toEqual([false, true, true, true, true]);
  });

  it('puts waiting for the user before running, and running before asleep', () => {
    expect(bots.map((bot) => botState(bot, panes.get(bot.id)))).toEqual(['needsYou', 'working', 'idle', 'idle', 'asleep']);
    expect(botState({ ...a, asleep: true }, panes.get('a')), 'a sleeping bot asking still asks').toBe('needsYou');
  });

  it('groups by state in order, leaving empty states out', () => {
    expect(groupByState(bots, panes).map((g) => [g.state, g.bots.map((b) => b.handle)])).toEqual([
      ['needsYou', ['깜이']], ['working', ['콩이']], ['idle', ['보리', '두부']], ['asleep', ['모모']],
    ]);
    expect(botCounts(bots, panes)).toEqual({ needsYou: 1, working: 1 });
  });

  it('groups by kind by default: the independent bots first, then the workspace bots, each in state order (MC-88)', () => {
    const waiting: SidebarBot = { id: 'g', handle: '호두', folder: '/bots/호두' };
    const withWaiting = new Map(panes).set('g', pane('g', { tone: 'wait', attention: { kind: 'approval', text: '권한', help: '승인' } }));
    expect(groupByKind([...bots, waiting], withWaiting).map((g) => [g.kind, g.bots.map((b) => b.handle)])).toEqual([
      ['independent', ['호두', '보리']], ['workspace', ['깜이', '콩이', '두부', '모모']],
    ]);
    expect(groupByKind([a, d], panes).map((g) => g.kind), 'an empty group is left out').toEqual(['workspace']);
  });

  it('puts the bots loops made for themselves in their own 루프봇 group, last (MC-250)', () => {
    const loopBots = new Set(['b']);
    expect(groupByKind([a, b, c], panes, loopBots).map((g) => [g.kind, g.bots.map((x) => x.handle)])).toEqual([
      ['independent', ['보리']], ['workspace', ['깜이']], ['loop', ['콩이']],
    ]);
    expect(botKind(b, loopBots)).toBe('loop');
    expect(botKind(a, loopBots)).toBe('workspace');
    expect(botKind(c, loopBots)).toBe('independent');
    expect(groupByKind([b], panes, loopBots).map((g) => g.kind), 'only loop bots: one group').toEqual(['loop']);
  });

  it('says in one line what each is doing', () => {
    expect(statusLine(a, panes.get('a'), undefined, t)).toBe('권한 요청');
    expect(statusLine(b, panes.get('b'), undefined, t)).toBe('PR #12 리뷰 중');
    expect(statusLine(b, pane('b', { tone: 'run' }), undefined, t)).toBe('bot.sidebar.line.working');
    expect(statusLine(c, panes.get('c'), undefined, t)).toBe('bot.sidebar.independent');
    expect(statusLine(d, panes.get('d'), '09:00', t)).toBe('bot.sidebar.nextRun{"at":"09:00"}');
    expect(statusLine(e, panes.get('e'), undefined, t)).toBe('bot.sidebar.asleep');
    expect(statusLine({ id: 'x', handle: 'x', workspaceId: 'w1' }, pane('x'), undefined, t)).toBe('Claude x');
  });

  it('searches the name, the workspace and the pane title', () => {
    expect(botMatches(a, panes.get('a'), ' 깜 ')).toBe(true);
    expect(botMatches(a, panes.get('a'), 'shop')).toBe(true);
    expect(botMatches(c, panes.get('c'), 'claude c')).toBe(true);
    expect(botMatches(c, panes.get('c'), 'zzz')).toBe(false);
  });
});

describe("a workspace's rows without its bots at work (MC-75)", () => {
  const row = (id: string, depth = 0): SidebarItem => ({ type: 'pane', id, depth });
  const plain: SidebarBot = { id: 'a', handle: '깜이', workspace: 'Shop', workspaceId: 'w1' };
  const instructed: SidebarBot = { id: 'b', handle: '콩이', workspace: 'Shop', workspaceId: 'w1', instructed: true };
  const scheduled: SidebarBot = { id: 'd', handle: '두부', workspace: 'Shop', workspaceId: 'w1', jobs: 1 };

  it('leaves out a bot with instructions or jobs, keeps a pane that is only named and the ordinary panes', () => {
    const items = [row('x'), row('a'), row('b'), row('d'), row('y')];
    expect(workspaceItems(items, [plain, instructed, scheduled]).map((item) => item.id)).toEqual(['x', 'a', 'y']);
  });

  it('keeps a bot at work that has delegated children under it, so they keep their parent', () => {
    const items = [row('b'), row('b-child', 1), row('d')];
    expect(workspaceItems(items, [instructed, scheduled]).map((item) => item.id)).toEqual(['b', 'b-child']);
  });

  it('keeps every row when there is no bot at work', () => {
    const items = [row('x'), row('a')];
    expect(workspaceItems(items, [plain])).toEqual(items);
  });
});

describe('what an independent bot watches (MC-108)', () => {
  const watcher: SidebarBot = {
    id: 'r', handle: '아롱이', folder: '/src/MightyCode',
    watches: [{ kind: 'workspace', label: 'MightyCode', workspaceId: 'w9' }, { kind: 'repo', label: 'owner/mighty' }],
  };

  it('says it in words, and nothing for a workspace bot, whose workspace says it', () => {
    expect(watchWords(watcher)).toBe('MightyCode, owner/mighty');
    expect(watchWords({ id: 'x', handle: '보리' })).toBe('');
    expect(watchWords({ ...watcher, workspace: 'Shop', workspaceId: 'w1' })).toBe('');
  });

  it('is found by what it watches', () => {
    expect(botMatches(watcher, undefined, 'mighty')).toBe(true);
    expect(botMatches(watcher, undefined, 'OWNER/')).toBe(true);
    expect(botMatches(watcher, undefined, 'shop')).toBe(false);
  });

  it('stays an independent bot', () => {
    expect(groupByKind([watcher], new Map()).map((g) => g.kind)).toEqual(['independent']);
  });
});
