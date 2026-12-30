// MC-573: 개선 방향 제안: the card asks before a loop takes a direction, and the start sheet says who evaluates.
import ko from '@locales/ko.json';
import { createElement, type ReactElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Bridge } from '../bridge/bridge';
import { devHost } from '../bridge/devHost';
import { translator } from '../i18n/locale';
import type { WizardAgent } from '../shell/botWizardRules';
import { Store } from '../store/store';
import { LoopAfterFields } from './LoopCreateSheet';
import { LoopProposalsCard } from './LoopProposals';
import {
  autoJudge, buildWorkspaceLoopStartArgs, defaultAfter, improvementKey, improvementName, loopStages, pauseGuideKey, pauseReasonWords,
  progressWords, whyProgressNow, type LoopAfter,
} from './model';
import { remoteLoopVerbs } from './remote';
import { loopTurns, whyTurn } from './rounds';
import type { LoopImprovement, LoopProposal, LoopProposals, LoopRecord } from './types';

const t = translator([ko]);

const proposal = (over: Partial<LoopProposal> = {}): LoopProposal => ({
  id: 'p1', stage: 'direction', round: 0, at: '2026-12-30T00:00:00Z', title: '검색 결과를 바로 거르기', why: '찾는 것을 빨리 본다',
  change: '글자를 넣는 동안 줄인다', others: ['버튼을 누를 때만: 한 번 더 눌러야 한다'],
  sources: [{ name: 'Raycast', url: 'https://example.com/raycast', lesson: '입력하는 동안 줄인다' }, { name: 'Alfred', url: 'javascript:alert(1)', lesson: '키보드로 고른다' }],
  status: 'waiting', ...over,
});
const loopOf = (proposals: LoopProposals | null, over: Partial<LoopRecord> = {}): LoopRecord => ({
  id: 'l', paneId: 'p', workspaceId: 'w', title: 't', goal: 'g', state: 'paused', pauseReason: 'proposal', phase: 'build', criteria: [],
  limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 5 }, iterations: [],
  guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
  costUsd: 0, startedAt: '2026-12-30T00:00:00Z', proposals, ...over,
});
const improvement = (over: Partial<LoopImprovement> = {}): LoopImprovement => ({
  round: 1, lens: 'ux', startedAt: '2026-12-30T01:00:00Z', outcome: 'kept', changedFiles: 1, added: 1, removed: 0, costUsd: 0, ...over,
});
function render(node: ReactElement): string {
  const services: AppServices = { t, bridge: new Bridge(devHost()), store: new Store() };
  return renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, node));
}
const card = (loop: LoopRecord, answer: (() => Promise<unknown>) | null = async () => null) => render(createElement(LoopProposalsCard, { loop, answer }));
const ask = { stage: 'direction', round: 0, at: '2026-12-30T00:00:00Z', outcome: 'found', agent: 'codex', costUsd: 0 };

describe('MC-573: the card', () => {
  it('asks to do it, to leave it, or to accept every later one of this loop', () => {
    const html = card(loopOf({ items: [proposal()], asks: [ask] }));
    for (const id of ['accept', 'decline', 'auto']) expect(html, id).toContain(`data-testid="loop-proposal-${id}"`);
    for (const words of ['검색 결과를 바로 거르기', '찾는 것을 빨리 본다', '버튼을 누를 때만', '입력하는 동안 줄인다', 'Codex의 제안', '시작하기 전']) expect(html, words).toContain(words);
    expect(html).not.toContain('loop-proposal-auto-switch');
  });

  it('links only to a web page', () => {
    const html = card(loopOf({ items: [proposal()] }));
    expect(html).toContain('title="https://example.com/raycast"');
    expect(html).not.toContain('javascript:');
    expect(html).toContain('<strong>Alfred</strong>');
  });

  it('asks nothing of a loop that goes on, and keeps what was answered with what came of it', () => {
    const loop = loopOf(
      { autoAccept: true, items: [proposal({ stage: 'improve', round: 1, status: 'accepted', auto: true }), proposal({ id: 'p2', status: 'declined' })] },
      { state: 'running', pauseReason: null, improvements: [improvement({ proposal: 'p1', outcome: 'reverted' })] },
    );
    const html = card(loop);
    expect(html).not.toContain('loop-proposal-accept');
    expect(html).toContain('지난 제안 2개');
    expect(html).toContain(ko['loop.ui.improve.outcome.reverted']);
    expect(html).toMatch(/data-testid="loop-proposal-auto-switch"[^>]*checked=""/);
  });

  it('gives a screen that may only read no buttons, and a finished loop no switch', () => {
    expect(card(loopOf({ items: [proposal()] }), null)).not.toContain('loop-proposal-accept');
    expect(card(loopOf({ items: [proposal({ status: 'accepted' })] }, { state: 'passed', pauseReason: null }))).not.toContain('loop-proposal-auto-switch');
  });

  it('says when nothing was proposed or nobody could be asked, and draws nothing for a loop that looks for none', () => {
    const html = card(loopOf(
      { items: [], asks: [{ ...ask, outcome: 'nothing' }, { ...ask, stage: 'improve', round: 1, outcome: 'unavailable', reason: 'no agent' }] },
      { state: 'running', pauseReason: null },
    ));
    expect(html).toContain('제안할 것이 없었습니다');
    expect(html).toContain('제안을 받지 못했습니다 · Codex: no agent');
    expect(card(loopOf(null))).toBe('');
    expect(card(loopOf({ autoAccept: false, items: [], asks: [] }, { state: 'running', pauseReason: null }))).toBe('');
  });
});

describe('MC-573: the words of a loop that looks for directions', () => {
  it('says why it waits and what to do', () => {
    expect(pauseReasonWords(loopOf({ items: [proposal()] }), t)).toBe('개선 방향에 답을 기다림');
    expect(pauseGuideKey(loopOf({}))).toBe('loop.ui.pause.guide.proposal');
  });

  it('says who looks, before the work and between improvements', () => {
    const looking = loopOf({}, { state: 'running', improve: { lenses: ['ux'], rounds: 1 }, progress: { step: 'propose', since: 's', agent: 'codex' } });
    expect(progressWords(looking, t)).toBe('개선 방향을 찾는 중 · Codex');
    expect(whyProgressNow(looking, t)).toContain('사용자 관점');
    const now = (loop: LoopRecord) => loopStages(loop).find((s) => s.at === 'now')?.stage;
    expect(now(looking)).toBe('work');
    const later = { n: 1, kind: 'build', outcome: 'passed', failed: [], changedFiles: 0, added: 0, removed: 0, costUsd: 0 } as const;
    expect(now({ ...looking, iterations: [{ ...later, failed: [] }] })).toBe('improve');
  });

  it('names an improvement by the proposal it carries out, and keeps two of one round apart', () => {
    const loop = loopOf(
      { items: [proposal(), proposal({ id: 'p2', title: '둘째' })] },
      { improvements: [improvement({ proposal: 'p1' }), improvement({ proposal: 'p2', startedAt: '2026-12-30T02:00:00Z' }), improvement({ lens: 'security', startedAt: '2026-12-30T03:00:00Z' })] },
    );
    const [first, second, third] = loop.improvements!;
    expect(improvementName(loop, first!, t)).toBe('검색 결과를 바로 거르기');
    expect(improvementName(loop, third!, t)).toBe(ko['loop.ui.lens.security']);
    expect(improvementName({ proposals: null }, first!, t)).toBe(ko['loop.ui.lens.ux']);
    expect(improvementKey(first!)).not.toBe(improvementKey(second!));
    expect(improvementKey(third!)).toBe('m1-security');
    const { turns } = loopTurns(loop);
    expect(new Set(turns.map((turn) => turn.key)).size).toBe(3);
    expect(whyTurn(loop, turns, 0, t)).toBe('하기로 한 제안을 구현합니다.');
  });
});

describe('MC-573: choosing at the start', () => {
  const agents = (ready: Record<string, boolean>): WizardAgent[] => ['claude', 'codex', 'gemini', 'pi', 'opencode'].map((id) => (
    { id, label: id.toUpperCase(), available: id in ready, signedIn: ready[id] === true, permissions: [], models: [] }));

  it('names the agent 자동 asks: another one than the one that works', () => {
    expect(autoJudge(agents({ claude: true, codex: true, gemini: true }), 'claude')).toBe('codex');
    expect(autoJudge(agents({ claude: true, codex: true }), 'codex')).toBe('claude');
    expect(autoJudge(agents({ claude: true, codex: false }), 'claude')).toBe('claude');
    expect(autoJudge(agents({ opencode: true }), 'opencode')).toBeNull();
  });

  const draw = (props: Partial<Parameters<typeof LoopAfterFields>[0]> = {}, after: LoopAfter = defaultAfter) =>
    render(createElement(LoopAfterFields, { after, busy: false, onChange: () => {}, ...props }));

  it('offers every agent there is, and says which one does the work', () => {
    const html = draw({ agents: agents({ claude: true, codex: true, gemini: true }), working: 'claude' });
    expect(html).toContain('자동 · CODEX');
    expect(html).toContain('CLAUDE (작업하는 에이전트)');
    expect(html).toMatch(/<option value="pi" disabled="">PI \(설치 안 됨\)/);
    expect(draw({ agents: agents({ claude: true }), working: 'claude' })).toContain('자동 · CLAUDE (다른 에이전트 없음)');
  });

  it('offers no proposals for a loop of another computer, whose agents are not known here', () => {
    const html = draw({ proposes: false });
    expect(html).not.toContain('loop-create-propose');
    expect(html).toContain(ko['loop.ui.create.judgeAuto']);
  });

  it('asks by default, and sends the choice', () => {
    const form = {
      goal: 'g', maxIterations: '5', maxMinutes: '60', maxCostUsd: '5',
      criteria: [{ id: 'c1', enabled: true, text: 'tests', check: { kind: 'command', command: 'npm test' }, level: 'L2' }],
    } as Parameters<typeof buildWorkspaceLoopStartArgs>[1];
    const sent = (after: LoopAfter) => {
      const built = buildWorkspaceLoopStartArgs({ workspaceId: 'w', agent: 'claude', model: '' }, form, after);
      if (!built.ok) throw new Error(built.errorKey);
      return built.args.propose;
    };
    expect(sent(defaultAfter)).toBe('ask');
    expect(sent({ ...defaultAfter, propose: 'auto' })).toBe('auto');
    expect(sent({ ...defaultAfter, propose: 'off' })).toBeUndefined();
  });

  it('answers a connected computer\'s loop there', () => {
    expect(remoteLoopVerbs(loopOf({ items: [proposal()] }), true)).toContain('proposal');
    expect(remoteLoopVerbs(loopOf(null), true)).not.toContain('proposal');
    expect(remoteLoopVerbs(loopOf({}, { state: 'passed' }), true)).not.toContain('proposal');
  });
});
