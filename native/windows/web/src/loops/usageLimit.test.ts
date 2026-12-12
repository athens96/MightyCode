// MC-227: Loop usage-limit fallback args, pause reason formatting, and Labs-gated LoopDetail controls.
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Bridge } from '../bridge/bridge';
import { devHost } from '../bridge/devHost';
import { translator } from '../i18n/locale';
import type { AppSnapshot } from '../store/models';
import { Store } from '../store/store';
import { LoopDetail } from './LoopDetail';
import { buildWorkspaceLoopStartArgs, defaultAfter, pauseReasonWords, type LoopDraftForm } from './model';
import type { LoopRecord } from './types';

const t = translator([{
  'loop.ui.pause.usageLimit': '사용 한도에 걸려 잠시 멈춤',
  'loop.ui.pause.usageLimitWithReset': '사용 한도에 걸려 잠시 멈춤 (초기화: {reset})',
  'loop.ui.fallback.toggle': '사용 한도에 걸리면 다른 에이전트로 이어가기',
  'loop.ui.fallback.agent': '이어갈 에이전트',
  'loop.ui.fallback.auto': '자동 (실험실 순서)',
  'loop.ui.fallback.switchedNote': '사용 한도로 {from}에서 {to}(으)로 전환해 이어가는 중입니다.',
  'loop.ui.state.running': '도는 중',
  'loop.ui.state.paused': '잠시 멈춤',
  'loop.ui.state.passed': '통과',
  'loop.ui.phase.build': '구현',
  'loop.ui.stat.iterations': '반복',
  'loop.ui.stat.cost': '비용',
  'loop.ui.stat.elapsed': '시간',
  'loop.ui.stat.guard': '검증 보호',
  'loop.ui.guard.clean': '깨끗함',
  'loop.ui.criteria.label': '기준',
  'loop.ui.duration.minutes': '{n}분',
  'loop.ui.action.pause': '잠시 멈춤',
  'loop.ui.action.resume': '계속',
  'loop.ui.action.stop': '멈추기',
  'loop.ui.action.forget': '목록에서 지우기',
  'loop.ui.action.closeDetail': '닫기',
  'loop.ui.timeline.empty': '아직 턴이 없습니다.',
}]);

const baseForm: LoopDraftForm = {
  goal: 'Implement feature',
  criteria: [{ id: 'c1', enabled: true, text: 'Tests pass', check: { kind: 'command', name: 'test', command: 'npm test' }, level: 'L2' }],
  maxIterations: '5',
  maxMinutes: '60',
  maxCostUsd: '5',
};

function makeSnapshot(overrides: Partial<AppSnapshot> = {}): AppSnapshot {
  return {
    workspaces: [{ id: 'ws-local', name: 'Local', path: '/repo', createdAt: '2026-12-03T00:00:00Z' }],
    sessions: [{ id: 'pane-1', workspaceId: 'ws-local', kind: 'claude', provider: 'codex', title: 'Loop · test', status: 'idle', createdAt: '2026-12-03T00:00:00Z' } as AppSnapshot['sessions'][number]],
    usageLimitHandoff: true,
    ...overrides,
  } as AppSnapshot;
}

function makeLoop(overrides: Partial<LoopRecord> = {}): LoopRecord {
  return {
    id: 'loop-1',
    paneId: 'pane-1',
    workspaceId: 'ws-local',
    title: 'Fix login',
    goal: 'Fix login',
    state: 'running',
    phase: 'build',
    criteria: [],
    limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [],
    guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
    costUsd: 0,
    startedAt: '2026-12-03T00:00:00Z',
    ...overrides,
  };
}

function servicesWith(snapshot: AppSnapshot): AppServices {
  const store = new Store();
  store.dispatch({ kind: 'snapshot', snapshot });
  return { t, bridge: new Bridge(devHost()), store };
}

describe('MC-227: Loop usage-limit continuation & pause UI', () => {
  it('formats usageLimit pause reason with and without reset time', () => {
    expect(pauseReasonWords({ state: 'paused', pauseReason: 'usageLimit' }, t)).toBe('사용 한도에 걸려 잠시 멈춤');
    expect(pauseReasonWords({ state: 'paused', pauseReason: 'usageLimit', limitResetsAt: '5:00 PM' }, t)).toBe(
      '사용 한도에 걸려 잠시 멈춤 (초기화: 5:00 PM)',
    );
    expect(pauseReasonWords({ state: 'running', pauseReason: 'usageLimit', limitResetsAt: '5:00 PM' }, t)).toBe('');
  });

  it('omits usageLimitFallback when off and includes it when set', () => {
    const off = buildWorkspaceLoopStartArgs({ workspaceId: 'ws-local', agent: 'claude', model: '' }, baseForm, defaultAfter, null);
    expect(off.ok).toBe(true);
    if (off.ok) expect('usageLimitFallback' in off.args).toBe(false);

    const fresh = buildWorkspaceLoopStartArgs({ workspaceId: 'ws-local', agent: 'claude', model: '' }, baseForm, defaultAfter, 'auto', true);
    expect(fresh.ok && fresh.args).toMatchObject({ freshContext: true, usageLimitFallback: 'auto' });
    expect(off.ok && off.args).not.toHaveProperty('freshContext');

    const explicitOff = buildWorkspaceLoopStartArgs({ workspaceId: 'ws-local', agent: 'claude', model: '' }, baseForm, defaultAfter, 'off');
    expect(explicitOff.ok).toBe(true);
    if (explicitOff.ok) expect('usageLimitFallback' in explicitOff.args).toBe(false);

    const auto = buildWorkspaceLoopStartArgs({ workspaceId: 'ws-local', agent: 'claude', model: '' }, baseForm, defaultAfter, 'auto');
    expect(auto.ok).toBe(true);
    if (auto.ok) expect(auto.args.usageLimitFallback).toBe('auto');

    const codex = buildWorkspaceLoopStartArgs({ workspaceId: 'ws-local', agent: 'claude', model: '' }, baseForm, defaultAfter, 'codex');
    expect(codex.ok).toBe(true);
    if (codex.ok) expect(codex.args.usageLimitFallback).toBe('codex');
  });

  it('shows live fallback toggle in LoopDetail only when Labs switch is ON on an active local loop', () => {
    const loop = makeLoop({ usageLimitFallback: 'auto', switchedFromProvider: 'claude' });
    const onHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: servicesWith(makeSnapshot({ usageLimitHandoff: true })) }, createElement(LoopDetail, { loop })),
    );
    expect(onHtml).toContain('data-testid="loop-detail-fallback"');
    expect(onHtml).toContain('data-testid="loop-detail-fallback-agent"');
    expect(onHtml).toContain('사용 한도로 Claude에서 Codex(으)로 전환해 이어가는 중입니다.');

    const labsOffHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: servicesWith(makeSnapshot({ usageLimitHandoff: false })) }, createElement(LoopDetail, { loop })),
    );
    expect(labsOffHtml).not.toContain('data-testid="loop-detail-fallback"');

    const sshSnap = makeSnapshot({
      usageLimitHandoff: true,
      workspaces: [{ id: 'ws-local', name: 'Remote', path: '', createdAt: '2026-12-03T00:00:00Z', ssh: { machine: 'm', dir: '/repo', host: 'h' } }],
    });
    const sshHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: servicesWith(sshSnap) }, createElement(LoopDetail, { loop })),
    );
    expect(sshHtml).not.toContain('data-testid="loop-detail-fallback"');

    const passedHtml = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: servicesWith(makeSnapshot({ usageLimitHandoff: true })) }, createElement(LoopDetail, { loop: makeLoop({ state: 'passed' }) })),
    );
    expect(passedHtml).not.toContain('data-testid="loop-detail-fallback"');
  });
});
