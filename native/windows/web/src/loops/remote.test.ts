// MC-293: a connected computer's loops in the loops tab: a group per computer, steered there while it is connected, kept as last seen
// while it is not, and shown in the main area without any of this computer's worktree or pane parts.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import { LoopTab } from './LoopTab';
import { RemoteLoopDetail } from './RemoteLoopDetail';
import { filterRemoteGroups, findRemoteLoop, isRemoteLoopKey, remoteGroupNote, remoteLoopKey, remoteLoopVerbs } from './remote';
import type { LoopRecord, RemoteLoopGroup } from './types';

const t = translator([{
  'remote.mirror.server': '원격 · {name}',
  'loop.ui.remote.disconnected': '연결 끊김 · 마지막으로 본 상태',
  'loop.ui.remote.off': '그 컴퓨터에서 루프가 꺼져 있습니다.',
  'loop.ui.remote.empty': '그 컴퓨터에 루프가 없습니다.',
  'loop.ui.remote.cut': '최근 것만',
  'loop.ui.remote.runsThere': '이 루프는 {host}에서 돕니다.',
  'loop.ui.action.pause': '잠시 멈춤',
  'loop.ui.action.stop': '멈추기',
  'loop.ui.detail.merge': '루프 병합',
}]);

function loop(over: Partial<LoopRecord> = {}): LoopRecord {
  return {
    id: 'far-1',
    paneId: 'host-pane',
    workspaceId: 'host-ws',
    title: 'Fix the flaky test',
    goal: 'Tests pass',
    state: 'running',
    phase: 'build',
    criteria: [{ id: 'c1', text: 'Unit tests', check: { kind: 'command', command: 'npm test' }, level: 'L2', status: 'pending' }],
    limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [],
    guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
    costUsd: 0.2,
    startedAt: '2026-12-09T01:00:00Z',
    remote: { connectionId: 'conn-1', hostName: 'studio-pc' },
    ...over,
  } as LoopRecord;
}

function group(over: Partial<RemoteLoopGroup> = {}): RemoteLoopGroup {
  return { connectionId: 'conn-1', hostName: 'studio-pc', live: true, enabled: true, loops: [loop()], ...over };
}

describe('remote loops (MC-293)', () => {
  it('keys a remote loop by its computer and finds it again', () => {
    const key = remoteLoopKey('conn-1', 'far-1');
    expect(isRemoteLoopKey(key)).toBe(true);
    expect(isRemoteLoopKey('far-1')).toBe(false);
    const groups = [group(), group({ connectionId: 'conn-2', loops: [loop({ id: 'far-1', title: 'other' })] })];
    expect(findRemoteLoop(groups, key)?.loop.title).toBe('Fix the flaky test');
    expect(findRemoteLoop(groups, remoteLoopKey('conn-2', 'far-1'))?.group.connectionId).toBe('conn-2');
    expect(findRemoteLoop(groups, remoteLoopKey('conn-3', 'far-1'))).toBeNull();
    expect(findRemoteLoop(groups, 'far-1')).toBeNull();
  });

  it('offers what the loop state allows, and nothing while its computer is not connected', () => {
    expect(remoteLoopVerbs(loop(), true)).toEqual(['pause', 'stop', 'note']);
    expect(remoteLoopVerbs(loop({ pausing: true }), true)).toEqual(['resume', 'stop', 'note']);
    expect(remoteLoopVerbs(loop({ state: 'paused' }), true)).toEqual(['resume', 'stop', 'note']);
    expect(remoteLoopVerbs(loop({ state: 'passed', bot: 'loop-bot' }), true)).toEqual(['merge', 'forget']);
    expect(remoteLoopVerbs(loop({ state: 'passed', bot: 'loop-bot', mergedCommit: 'abc' }), true)).toEqual(['forget']);
    expect(remoteLoopVerbs(loop({ state: 'stopped', completedAt: '2026-12-09T02:00:00Z' }), true)).toEqual([]);
    expect(remoteLoopVerbs(loop(), false)).toEqual([]);
  });

  it('says why a group shows nothing, or not everything', () => {
    expect(remoteGroupNote(group({ error: 'no full access' }))).toEqual({ key: 'error', text: 'no full access' });
    expect(remoteGroupNote(group({ live: false }))?.key).toBe('loop.ui.remote.disconnected');
    expect(remoteGroupNote(group({ enabled: false, loops: [] }))?.key).toBe('loop.ui.remote.off');
    expect(remoteGroupNote(group({ loops: [] }))?.key).toBe('loop.ui.remote.empty');
    expect(remoteGroupNote(group({ cut: true }))?.key).toBe('loop.ui.remote.cut');
    expect(remoteGroupNote(group())).toBeNull();
    expect(filterRemoteGroups([group()], () => false)).toEqual([group({ loops: [] })]);
  });

  it('lists each computer in a group of its own, with its state as a dot and words', () => {
    const store = new Store();
    store.dispatch({ kind: 'remoteLoops', groups: [group(), group({ connectionId: 'conn-2', hostName: 'laptop', live: false })] });
    expect(store.getState().remoteLoops).toHaveLength(2);
    const services = { bridge: { call: () => Promise.resolve(null) }, store, t } as unknown as AppServices;
    const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services },
      createElement(LoopTab, { search: '', selectedLoopId: remoteLoopKey('conn-1', 'far-1') })));
    expect(html.match(/data-testid="sidebar-remote-loops"/g)).toHaveLength(2);
    expect(html).toContain('원격 · studio-pc');
    expect(html).toContain('원격 · laptop');
    expect(html).toContain('연결 끊김 · 마지막으로 본 상태');
    expect(html).toContain(`data-loop-id="${remoteLoopKey('conn-1', 'far-1')}"`);
    expect(html).toContain('aria-current="true"');
    expect(html).not.toContain('border-left');
  });

  it('shows a remote loop where it runs and steers it only while connected', () => {
    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t } as unknown as AppServices;
    const live = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services },
      createElement(RemoteLoopDetail, { loop: loop(), group: group() })));
    expect(live).toContain('이 루프는 studio-pc에서 돕니다.');
    expect(live).toContain('data-testid="remote-loop-pause"');
    expect(live).toContain('data-testid="remote-loop-stop"');
    expect(live).toContain('data-testid="remote-loop-note"');
    const away = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services },
      createElement(RemoteLoopDetail, { loop: loop(), group: group({ live: false }) })));
    expect(away).toContain('data-testid="remote-loop-disconnected"');
    expect(away).not.toContain('data-testid="remote-loop-pause"');
    expect(away).not.toContain('data-testid="remote-loop-note"');
  });
});
