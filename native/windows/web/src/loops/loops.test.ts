import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { Bridge } from '../bridge/bridge';
import { devHost } from '../bridge/devHost';
import { ServicesContext, type AppServices } from '../app/context';
import { isLoopShortcut, type EnterKey } from '../composer/keys';
import { busySendRows, isLoopChoice, loopRow, SendMenu } from '../composer/Toolbar';
import type { WorktreeAgent } from '../composer/types';
import { translator } from '../i18n/locale';
import { Sidebar } from '../shell/Sidebar';
import { macShortcutAction, shortcutAction } from '../shell/shortcuts';
import type { ShellModel } from '../shell/types';
import { Store } from '../store/store';
import { LoopBand } from './LoopBand';
import { LoopAfterFields } from './LoopCreateSheet';
import { LoopDetail } from './LoopDetail';
import { LoopProgressCard } from './LoopProgressCard';
import { LoopFinishBar, MERGE_TRACK_STAGES, mergeTrackStates } from './LoopFinish';
import { LoopTab } from './LoopTab';
import {
  activeLoopForPane, addCustomCriterion, buildLoopStartArgs, buildWorkspaceLoopStartArgs, criterionDetail, normalizeCheckFolder, editDraftCriterionText, drivenMinutes, elapsedMinutes,
  firstFailingCriterion, formFromDraft, formatLimitUsd, formatMinutes, formatUsd, groupLoops,
  iterationProgress, loopCounts, loopGroup, loopMatches, loopRowText, meterFraction,
  defaultAfter, improvementChip, loopEntryAllowed, loopLenses, pauseReasonWords, removeDraftCriterion, RUBRIC_CHARS, rowChip, stateChip, type LoopAfter, toggleDraftCriterion, toggleLens,
  formatElapsed, loopContinues, loopRunsAgain, roundsPerRun, loopMergeAction, MERGE_ATTEMPTS, mergeStepActive, mergeStepLine, loopOfBotPane, loopOffersResolve, loopReview, offersDiscard, loopStages, progressLine, progressShown, progressWords, verdictChip, hasReleaseTask,
} from './model';
import { buildLoopReport } from './report';
import type { LoopIteration, LoopRecord } from './types';

const t = translator([{
  'loop.ui.tab': '루프',
  'loop.ui.tabHelp': '루프 목록 ({key})',
  'loop.ui.tabWaiting': '{count}개가 나를 기다림',
  'loop.ui.tabRunning': '{count}개 도는 중',
  'loop.ui.group.waiting': '나를 기다림',
  'loop.ui.group.running': '도는 중',
  'loop.ui.group.finished': '끝남',
  'loop.ui.state.running': '도는 중',
  'loop.ui.state.paused': '잠시 멈춤',
  'loop.ui.state.pausing': '멈추는 중',
  'loop.ui.state.guard': '가드 경고',
  'loop.ui.state.passed': '통과',
  'loop.ui.state.failed': '실패',
  'loop.ui.state.stopped': '멈춤',
  'loop.ui.phase.build': '구현 중',
  'loop.ui.phase.verify': '확인 중',
  'loop.ui.phase.repair': '고치는 중',
  'loop.ui.phase.done': '끝남',
  'loop.ui.stop.passed': '모두 통과',
  'loop.ui.stop.maxIterations': '최대 반복 도달',
  'loop.ui.stop.maxMinutes': '시간 상한 도달',
  'loop.ui.stop.maxCost': '비용 상한 도달',
  'loop.ui.stop.budget': '하루 예산 도달',
  'loop.ui.stop.sameFailure': '같은 실패 반복',
  'loop.ui.stop.person': '직접 멈춤',
  'loop.ui.stop.repairEnded': '수리 턴 종료',
  'loop.ui.stop.paneClosed': '창이 닫힘',
  'loop.ui.stop.criterionUnrunnable': '기준을 실행할 수 없음',
  'loop.ui.pause.checkTimedOut': '확인 시간 초과로 멈춤',
  'loop.ui.iteration.flaky': '흔들린 확인 {count}개',
  'loop.ui.guard.testsRemoved': '테스트 삭제됨',
  'loop.ui.guard.skipAdded': '건너뛰기 추가됨',
  'loop.ui.guard.protectedChanged': '보호 파일 변경됨',
  'loop.ui.guard.noNewTest': '새 테스트 없음',
  'loop.ui.guard.unavailableNoGit': '꺼짐 (git 없음)',
  'loop.ui.criteria.needsNewTest': '새 테스트 필요',
  'loop.ui.guard.clean': '없음',
  'loop.ui.guard.flagCount': '{count}건',
  'loop.ui.guard.title': '가드 경고',
  'loop.ui.guard.protectedFiles': '보호 파일 {count}개',
  'loop.ui.guard.tests': '테스트 {start} → {now}',
  'loop.ui.guard.skips': 'skip 추가 {count}건',
  'loop.ui.guard.touched': '건드린 파일',
  'loop.ui.iterationRatio': '반복 {n}/{max}',
  'loop.ui.iterationNumber': '반복 {n}',
  'loop.ui.iteration.changedFiles': '바뀐 파일 {count}개',
  'loop.ui.row.failing': '{name} 실패',
  'loop.ui.row.pausedHint': '계속할 수 있음',
  'loop.ui.duration.minutes': '{n}분',
  'loop.ui.duration.hours': '{n}시간',
  'loop.ui.duration.hoursMinutes': '{h}시간 {m}분',
  'loop.ui.action.pause': '잠시 멈춤',
  'loop.ui.action.pauseHelp': '현재 턴과 확인이 끝나면 멈춥니다',
  'loop.ui.action.resume': '계속',
  'loop.ui.action.resumeHelp': '확인을 먼저 돌린 뒤 필요하면 고칩니다',
  'loop.ui.action.stop': '멈추기',
  'loop.ui.action.stopHelp': '지금 바로 멈춥니다',
  'loop.ui.action.forget': '루프 지우기',
  'loop.ui.action.viewInPane': '창에서 보기',
  'loop.ui.action.closeDetail': '닫기',
  'loop.ui.band.label': '루프',
  'loop.ui.band.view': '루프 보기',
  'loop.ui.sendMenu': '될 때까지 반복…',
  'loop.ui.sendMenuHelp': '조건이 모두 통과할 때까지 자동으로 고치고 확인합니다',
  'loop.ui.criteria.label': '확인',
  'loop.ui.kind.build': '구현',
  'loop.ui.kind.repair': '수리',
  'loop.ui.outcome.running': '도는 중',
  'loop.ui.outcome.passed': '통과',
  'loop.ui.outcome.failed': '실패',
  'loop.ui.outcome.stopped': '멈춤',
  'loop.ui.stat.iterations': '반복',
  'loop.ui.stat.cost': '비용',
  'loop.ui.stat.elapsed': '시간',
  'loop.ui.stat.guard': '가드',
  'loop.ui.startButton': '루프 시작',
  'loop.ui.empty': '아직 루프가 없습니다.',
  'loop.ui.timeline.empty': '아직 실행된 반복이 없습니다.',
  'loop.ui.timeline.started': '시작 · {at}',
  'loop.ui.detail.baseCommit': '기준 커밋 {sha}',
  'loop.ui.detail.pane': '창: {pane}',
  'compare.menu': '비교 실행…',
  'compare.menuHelp': '여러 에이전트에서 나란히 실행',
  'composer.busySend.title': '실행 중 보내기',
  'composer.busySend.queue': '대기열',
  'composer.busySend.worktree': '워크트리 · {agent}',
}]);

const makeLoop = (over: Partial<LoopRecord> = {}): LoopRecord => ({
  id: 'loop-1',
  paneId: 'p1',
  workspaceId: 'w1',
  title: 'CI 초록불까지',
  goal: 'Fix all failing tests',
  state: 'running',
  phase: 'verify',
  criteria: [
    { id: 'c1', text: '타입 검사', check: { kind: 'verifyConfig', name: 'typecheck', command: 'tsc' }, level: 'L1', status: 'passed', evidence: null },
    { id: 'c2', text: '단위 테스트', check: { kind: 'command', name: 'test', command: 'npm test' }, level: 'L2', status: 'failed', evidence: { level: 'L2', summary: '12 passed, 1 failed' } },
  ],
  criteriaHash: 'ab12cd34',
  limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
  iterations: [
    { n: 1, kind: 'build', runId: 'run-1', startedAt: '2026-11-28T00:00:00Z', finishedAt: '2026-11-28T00:04:00Z', outcome: 'failed', failed: ['c1', 'c2'], changedFiles: 3, added: 24, removed: 5, costUsd: 0.55 },
    { n: 2, kind: 'repair', runId: 'run-2', startedAt: '2026-11-28T00:04:00Z', finishedAt: '2026-11-28T00:09:00Z', outcome: 'failed', failed: ['c2'], changedFiles: 2, added: 18, removed: 6, costUsd: 0.65 },
  ],
  guard: { protectedFiles: 42, touched: [], testsAtStart: 310, testsNow: 310, skipsAdded: 0, flags: [] },
  costUsd: 1.2,
  startedAt: '2026-11-28T00:00:00Z',
  finishedAt: null,
  stopReason: null,
  baseCommit: 'a91c2e0f',
  ...over,
});

describe('loop grouping and counts (MC-119)', () => {
  const running = makeLoop({ id: 'r1', state: 'running' });
  const paused = makeLoop({ id: 'p1', state: 'paused', title: 'PR 리뷰 반영' });
  const guarded = makeLoop({
    id: 'g1',
    state: 'running',
    title: '테스트 보호 경고',
    guard: { protectedFiles: 10, touched: ['a.test.ts'], testsAtStart: 20, testsNow: 19, skipsAdded: 0, flags: ['protectedChanged', 'testsRemoved'] },
  });
  const passed = makeLoop({ id: 'd1', state: 'passed', stopReason: 'passed' });
  const failedWithFlag = makeLoop({
    id: 'f1',
    state: 'failed',
    stopReason: 'sameFailure',
    guard: { protectedFiles: 10, touched: [], testsAtStart: 20, testsNow: 19, skipsAdded: 0, flags: ['testsRemoved'] },
  });
  const stopped = makeLoop({ id: 's1', state: 'stopped', stopReason: 'person' });
  const draft = makeLoop({ id: 'dr1', state: 'draft' });

  it('groups paused loops under waiting, running ones (guard flags or not) under running, terminal states under finished', () => {
    expect(loopGroup(paused)).toBe('waiting');
    expect(loopGroup(guarded)).toBe('running');
    expect(loopGroup(running)).toBe('running');
    expect(loopGroup(passed)).toBe('finished');
    expect(loopGroup(failedWithFlag)).toBe('finished');
    expect(loopGroup(stopped)).toBe('finished');
    expect(loopGroup(draft)).toBeNull();

    const groups = groupLoops([running, paused, guarded, passed, failedWithFlag, stopped, draft]);
    expect(groups.map((g) => [g.group, g.loops.map((l) => l.id)])).toEqual([
      ['waiting', ['p1']],
      ['running', ['r1', 'g1']],
      ['finished', ['d1', 'f1', 's1']],
    ]);
  });

  it('omits empty groups and tallies counts accurately', () => {
    expect(groupLoops([running]).map((g) => g.group)).toEqual(['running']);
    expect(loopCounts([running, paused, guarded, passed, stopped, draft])).toEqual({
      waiting: 1,
      running: 2,
      finished: 2,
      completed: 0,
      total: 5,
    });
  });

  it('keeps a loop the person completed in its own 완료 group, last (MC-249)', () => {
    const done = { ...passed, id: 'done', completedAt: '2026-12-05T10:00:00Z' };
    expect(loopGroup(done)).toBe('completed');
    expect(loopGroup(passed)).toBe('finished');
    expect(groupLoops([done, running, passed]).map((g) => g.group)).toEqual(['running', 'finished', 'completed']);
    expect(loopCounts([done, passed]).completed).toBe(1);
    expect(loopCounts([done, passed]).finished).toBe(1);
  });

  it('matches sidebar search against title, goal, stop reason, and criteria', () => {
    expect(loopMatches(running, '초록')).toBe(true);
    expect(loopMatches(running, 'npm test')).toBe(true);
    expect(loopMatches(failedWithFlag, 'samefailure')).toBe(true);
    expect(loopMatches(running, 'unrelated-xyz')).toBe(false);
  });

  it('finds the active loop (running or paused) for a pane from the loops list', () => {
    const loops = [
      makeLoop({ id: 'done', paneId: 'p1', state: 'passed' }),
      makeLoop({ id: 'active', paneId: 'p1', state: 'paused' }),
      makeLoop({ id: 'other', paneId: 'p2', state: 'running' }),
    ];
    expect(activeLoopForPane(loops, 'p1')?.id).toBe('active');
    expect(activeLoopForPane(loops, 'p2')?.id).toBe('other');
    expect(activeLoopForPane(loops, 'p3')).toBeUndefined();
    expect(activeLoopForPane([makeLoop({ id: 'done', paneId: 'p1', state: 'stopped' })], 'p1')).toBeUndefined();
  });
});

describe('loop row text and formatters (MC-119)', () => {
  it('formats running row with iteration ratio, first failing criterion, and cost', () => {
    const loop = makeLoop();
    expect(iterationProgress(loop)).toEqual({ current: 2, max: 10 });
    expect(firstFailingCriterion(loop)?.id).toBe('c2');
    expect(loopRowText(loop, t)).toEqual({
      iterations: '반복 2/10',
      detail: '반복 2/10 · 단위 테스트 실패',
      cost: '$1.20', // MC-132: no cost limit, the cost alone
    });
    expect(stateChip(loop, t)).toEqual({ label: '도는 중', tone: 'run' });
  });

  it('highlights guard flags and paused state on waiting rows', () => {
    const guarded = makeLoop({
      state: 'running',
      guard: { protectedFiles: 12, touched: ['a.test.ts'], testsAtStart: 50, testsNow: 49, skipsAdded: 0, flags: ['protectedChanged'] },
    });
    expect(loopRowText(guarded, t).detail).toBe('반복 2/10 · 보호 파일 변경됨');
    expect(stateChip(guarded, t)).toEqual({ label: '가드 경고', tone: 'wait' });

    const paused = makeLoop({ state: 'paused' });
    expect(loopRowText(paused, t).detail).toBe('반복 2/10 · 계속할 수 있음');
    expect(stateChip(paused, t)).toEqual({ label: '잠시 멈춤', tone: 'wait' });
  });

  it('shows stop reason on failed/stopped rows and spent cost on passed rows', () => {
    const passed = makeLoop({ state: 'passed', stopReason: 'passed', costUsd: 0.8 });
    expect(loopRowText(passed, t).detail).toBe('반복 2/10 · $0.80');
    expect(stateChip(passed, t)).toEqual({ label: '통과', tone: 'done' });

    const failed = makeLoop({ state: 'failed', stopReason: 'sameFailure' });
    expect(loopRowText(failed, t).detail).toBe('반복 2/10 · 같은 실패 반복');
    expect(stateChip(failed, t)).toEqual({ label: '실패', tone: 'err' });
  });

  it('formats meters, USD, and elapsed minutes cleanly', () => {
    expect(meterFraction(1.2, 5)).toBeCloseTo(0.24);
    expect(meterFraction(8, 5)).toBe(1);
    expect(meterFraction(1, 0)).toBe(0);
    expect(formatUsd(1.2)).toBe('$1.20');
    expect(formatLimitUsd(5)).toBe('$5');
    expect(formatLimitUsd(5.5)).toBe('$5.50');
    expect(formatMinutes(12, t)).toBe('12분');
    expect(formatMinutes(120, t)).toBe('2시간');
    expect(formatMinutes(95, t)).toBe('1시간 35분');
    expect(elapsedMinutes('2026-11-28T00:00:00Z', '2026-11-28T00:15:00Z')).toBe(15);
    const at = (state: 'running' | 'paused', activeAt?: string) => drivenMinutes(
      { state, startedAt: '2026-11-28T00:00:00Z', activeMinutes: 20.5, activeAt }, Date.parse('2026-11-28T14:00:00Z'));
    expect(at('paused', '2026-11-28T00:20:30Z')).toBe(20); // the night it was paused is not counted
    expect(at('running', '2026-11-28T13:55:00Z')).toBe(25);
    expect(at('running')).toBe(20);
  });
});

describe('loop create-sheet logic (MC-119)', () => {
  const draft = makeLoop({
    id: 'draft',
    state: 'draft',
    goal: 'Draft goal',
    criteria: [
      { id: 'c1', text: 'Typecheck', check: { kind: 'verifyConfig', name: 'typecheck', command: 'tsc' }, level: 'L1', status: 'pending', evidence: null },
      { id: 'c2', text: 'Checklist item', check: { kind: 'checklist', name: 'check' }, level: 'L1', status: 'pending', evidence: null },
    ],
    limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
  });

  it('MC-143: without a draft the time is long enough for checks, a judgement and improvements (the host\'s own default)', () => {
    expect(formFromDraft(null, 'g').maxMinutes).toBe('360');
  });

  it('prefills composer goal over draft goal and enables all drafted criteria', () => {
    const form = formFromDraft(draft, 'Fix CI on PR #214');
    expect(form.goal).toBe('Fix CI on PR #214');
    expect(form.criteria.map((c) => [c.id, c.enabled, c.text])).toEqual([
      ['c1', true, 'Typecheck'],
      ['c2', true, 'Checklist item'],
    ]);
    expect(form.maxIterations).toBe('10');
    expect(form.maxMinutes).toBe('120');
    expect(form.maxCostUsd).toBe('5');

    expect(formFromDraft(draft, '   ').goal).toBe('Draft goal');
  });

  // MC-130: a check of one's own is three plain fields, and its folder stays inside the workspace.
  it('takes a check in words, a command and a folder, and shows where and what in its detail line', () => {
    expect(normalizeCheckFolder('')).toBe('');
    expect(normalizeCheckFolder(' ./native/tauri/ ')).toBe('native/tauri');
    expect(normalizeCheckFolder('/etc')).toBeNull();
    expect(normalizeCheckFolder('C:\\x')).toBeNull();
    expect(normalizeCheckFolder('web/../..')).toBeNull();
    const form = formFromDraft(draft, 'Goal');
    expect(addCustomCriterion(form, { description: '', command: '  ', folder: '' })).toEqual({ ok: false, errorKey: 'loop.ui.create.commandMissing' });
    expect(addCustomCriterion(form, { description: 'x', command: 'npm test', folder: '../up' })).toEqual({ ok: false, errorKey: 'loop.ui.create.folderInvalid' });
    const added = addCustomCriterion(form, { description: '로그인 테스트가 통과', command: 'npm test -- login', folder: 'web' });
    expect(added.ok).toBe(true);
    if (!added.ok) return;
    const custom = added.form.criteria[added.form.criteria.length - 1]!;
    expect(custom.text).toBe('로그인 테스트가 통과');
    expect(custom.check).toEqual({ kind: 'command', name: '로그인 테스트가 통과', command: 'npm test -- login', cwd: 'web' });
    expect(custom.level).toBe('L2');
    const tt = translator([{ 'loop.ui.create.workspaceTop': '워크스페이스 맨 위', 'loop.ui.create.verifyConfig': '.mighty.yaml 검증' }]);
    expect(criterionDetail(custom, tt)).toBe('web · npm test -- login');
    expect(criterionDetail({ check: { kind: 'command', command: 'cargo test', cwd: null } }, tt)).toBe('워크스페이스 맨 위 · cargo test');
    expect(criterionDetail({ check: { kind: 'verifyConfig', name: 'browser' } }, tt)).toBe('.mighty.yaml 검증 · browser');
    expect(criterionDetail({ check: { kind: 'checklist' } }, tt)).toBe('');
    const plain = addCustomCriterion(form, { description: '', command: 'npm run build', folder: '' });
    expect(plain.ok && plain.form.criteria[plain.form.criteria.length - 1]!.text).toBe('npm run build');
    expect(plain.ok && plain.form.criteria[plain.form.criteria.length - 1]!.level).toBe('L1');
  });

  it('ticks the tests the host proposes and leaves its quicker checks off', () => {
    const proposed = formFromDraft({
      criteria: [
        { id: 'c1', text: 'Rust 테스트가 모두 통과', check: { kind: 'command', command: 'cargo test', cwd: 'native/tauri' }, level: 'L2', status: 'pending' },
        { id: 'c2', text: 'Rust 빌드가 통과', check: { kind: 'command', command: 'cargo check', cwd: 'native/tauri' }, level: 'L1', status: 'pending' },
      ],
    } as Partial<LoopRecord>, 'Goal');
    expect(proposed.criteria.map((c) => c.enabled)).toEqual([true, false]);
    const onlyQuick = formFromDraft({
      criteria: [{ id: 'c1', text: 'lint', check: { kind: 'command', command: 'npm run lint' }, level: 'L1', status: 'pending' }],
    } as Partial<LoopRecord>, 'Goal');
    expect(onlyQuick.criteria[0]!.enabled).toBe(true);
  });

  it('toggles, edits, adds, and removes criteria immutably', () => {
    let form = formFromDraft(draft, 'Goal');
    form = toggleDraftCriterion(form, 'c1');
    expect(form.criteria[0]?.enabled).toBe(false);
    form = editDraftCriterionText(form, 'c2', 'Updated checklist');
    expect(form.criteria[1]?.text).toBe('Updated checklist');

    const added = addCustomCriterion(form, { description: 'e2e', command: 'npm run e2e', folder: '' });
    expect(added.ok).toBe(true);
    if (added.ok) {
      expect(added.form.criteria).toHaveLength(3);
      const custom = added.form.criteria[2]!;
      expect(custom.check).toEqual({ kind: 'command', name: 'e2e', command: 'npm run e2e', cwd: null });
      expect(custom.level).toBe('L2');
      expect(custom.custom).toBe(true);

      const removed = removeDraftCriterion(added.form, custom.id);
      expect(removed.criteria).toHaveLength(2);
    }
  });

  it('MC-135: a loop starts in a workspace with its own bot: the workspace, agent and model go in the pane\'s place', () => {
    const base = formFromDraft(draft, 'Ship it');
    expect(buildWorkspaceLoopStartArgs({ workspaceId: '', agent: 'claude', model: '' }, base))
      .toEqual({ ok: false, errorKey: 'loop.ui.create.workspaceRequired' });
    expect(buildWorkspaceLoopStartArgs({ workspaceId: 'w1', agent: 'claude', model: '' }, { ...base, goal: ' ' }))
      .toEqual({ ok: false, errorKey: 'loop.ui.create.goalRequired' });
    const res = buildWorkspaceLoopStartArgs({ workspaceId: 'w1', agent: 'codex', model: ' gpt-5 ' }, base);
    expect(res.ok).toBe(true);
    if (res.ok) {
      expect(res.args).not.toHaveProperty('paneId');
      expect(res.args).toMatchObject({ workspaceId: 'w1', agent: 'codex', model: 'gpt-5', goal: 'Ship it' });
      expect(res.args.criteria.length).toBeGreaterThan(0);
    }
    const plain = buildWorkspaceLoopStartArgs({ workspaceId: 'w1', agent: '', model: '' }, base);
    expect(plain.ok && plain.args).toMatchObject({ agent: 'claude' });
    expect(plain.ok && 'model' in plain.args).toBe(false);
  });

  it('MC-137, MC-138: what happens after a pass goes with the start: the lenses in their order, and nothing when it is off', () => {
    const base = formFromDraft(draft, 'Ship it');
    const at = { workspaceId: 'w1', agent: 'claude', model: '' };
    const asked = (after = defaultAfter) => {
      const res = buildWorkspaceLoopStartArgs(at, base, after);
      if (!res.ok) throw new Error(res.errorKey);
      return { improve: res.args.improve, judge: res.args.judge };
    };
    expect(asked()).toEqual({ improve: { lenses: [...loopLenses], rounds: 1 }, judge: 'auto' });
    expect(asked({ lenses: ['ux'], rounds: 2, judge: 'codex' })).toEqual({ improve: { lenses: ['ux'], rounds: 2 }, judge: 'codex' });
    expect(asked({ ...defaultAfter, rounds: 0, judge: 'off' })).toEqual({ improve: null, judge: 'off' });
    expect(asked({ ...defaultAfter, lenses: [] }).improve).toBeNull();
    // MC-295: the rubric goes with the start only when someone judges and it says something.
    const rubricOf = (after: LoopAfter) => {
      const res = buildWorkspaceLoopStartArgs(at, base, after);
      if (!res.ok) throw new Error(res.errorKey);
      return res.args.rubric;
    };
    expect(rubricOf(defaultAfter)).toBeUndefined();
    expect(rubricOf({ ...defaultAfter, rubric: '  - Errors show a message\n' })).toBe('- Errors show a message');
    expect(rubricOf({ ...defaultAfter, rubric: '   ' })).toBeUndefined();
    expect(rubricOf({ ...defaultAfter, judge: 'off', rubric: '- Errors show a message' })).toBeUndefined();
    const without = toggleLens(defaultAfter, 'security');
    expect(without.lenses).toEqual(['correctness', 'performance', 'ux']);
    expect(toggleLens(without, 'security').lenses).toEqual([...loopLenses]);
    expect(defaultAfter.lenses).toEqual([...loopLenses]);
  });

  it('validates goal, executable criterion requirement, and numeric limits when building loopStart args', () => {
    const base = formFromDraft(draft, 'Ship it');

    // Empty goal rejected
    expect(buildLoopStartArgs('p1', { ...base, goal: '  ' })).toEqual({ ok: false, errorKey: 'loop.ui.create.goalRequired' });

    // Checklist alone (no command or verifyConfig) rejected
    const checklistOnly = toggleDraftCriterion(base, 'c1');
    expect(buildLoopStartArgs('p1', checklistOnly)).toEqual({ ok: false, errorKey: 'loop.ui.create.commandRequired' });

    // Invalid limits rejected
    expect(buildLoopStartArgs('p1', { ...base, maxIterations: '0' })).toEqual({ ok: false, errorKey: 'loop.ui.create.limitsInvalid' });
    expect(buildLoopStartArgs('p1', { ...base, maxMinutes: '1.5' })).toEqual({ ok: false, errorKey: 'loop.ui.create.limitsInvalid' });
    expect(buildLoopStartArgs('p1', { ...base, maxCostUsd: '-1' })).toEqual({ ok: false, errorKey: 'loop.ui.create.limitsInvalid' });

    // Valid payload
    const res = buildLoopStartArgs('p1', { ...base, maxCostUsd: '7.5' });
    expect(res.ok).toBe(true);
    if (res.ok) {
      expect(res.args.paneId).toBe('p1');
      expect(res.args.goal).toBe('Ship it');
      expect(res.args.criteria).toHaveLength(2);
      expect(res.args.limits).toEqual({ maxIterations: 10, maxMinutes: 120, maxCostUsd: 7.5 });
    }
  });
});

describe('shortcuts, send menu, store push, and rendering (MC-119)', () => {
  const enter = (over: Partial<EnterKey> = {}): EnterKey => ({
    key: 'Enter', isComposing: false, keyCode: 13, shiftKey: false, altKey: false, metaKey: false, ctrlKey: false, repeat: false, ...over,
  });

  it('maps ⌘3 / Ctrl+3 to tabLoops and ⌥⌘Enter / Ctrl+Alt+Enter to loop create shortcut', () => {
    expect(shortcutAction({ key: '3', code: 'Digit3', ctrlKey: true, shiftKey: false, altKey: false, metaKey: false })).toBe('tabLoops');
    expect(macShortcutAction({ key: '3', code: 'Digit3', ctrlKey: false, shiftKey: false, altKey: false, metaKey: true })).toBe('tabLoops');

    expect(isLoopShortcut(enter({ metaKey: true, altKey: true }), true)).toBe(true);
    expect(isLoopShortcut(enter({ ctrlKey: true, altKey: true }), true)).toBe(false);
    expect(isLoopShortcut(enter({ ctrlKey: true, altKey: true }), false)).toBe(true);
    expect(isLoopShortcut(enter({ metaKey: true, altKey: true }), false)).toBe(false);
    expect(isLoopShortcut(enter({ ctrlKey: true, altKey: true, repeat: true }), false)).toBe(false);
    expect(isLoopShortcut(enter({ ctrlKey: true, altKey: true, isComposing: true }), false)).toBe(false);
  });

  it('adds ↻ 될 때까지 반복… to the send menus when enabled', () => {
    const agents: WorktreeAgent[] = [{ agent: 'claude', label: 'Claude', detail: 'Claude', enabled: true }];
    const rows = busySendRows(agents, null, t, true, true, true);
    expect(rows[rows.length - 1]).toEqual(loopRow(t, true));
    expect(isLoopChoice(agents, rows.length - 1, true)).toBe(true);
    const winRow = loopRow(t, false);
    const macRow = loopRow(t, true);
    expect(winRow.kind === 'action' ? winRow.shortcut : '').toBe('Ctrl+Alt+Enter');
    expect(macRow.kind === 'action' ? macRow.shortcut : '').toBe('⌥⌘Enter');

    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t } as unknown as AppServices;
    const html = renderToStaticMarkup(
      createElement(ServicesContext.Provider, { value: services },
        createElement(SendMenu, { onCompare: () => {}, onLoop: () => {}, mac: true, onClose: () => {} })),
    );
    expect(html).toContain('↻ 될 때까지 반복…');
    expect(html).toContain('⌥⌘Enter');
  });

  it('handles loops push in the store and renders Sidebar tab, LoopTab, LoopDetail, and LoopBand', () => {
    const store = new Store();
    const active = makeLoop({ id: 'loop-run', paneId: 'p1', state: 'running' });
    const guarded = makeLoop({
      id: 'loop-wait',
      paneId: 'p2',
      state: 'paused',
      title: '리뷰 반영',
      guard: { protectedFiles: 12, touched: ['src/foo.test.ts'], testsAtStart: 100, testsNow: 99, skipsAdded: 1, flags: ['protectedChanged', 'testsRemoved'] },
    });
    const counts = { questions: 0, permissions: 0, errors: 0, running: 1, done: 0, stopped: 0, idle: 0 };
    store.dispatch({
      kind: 'snapshot',
      snapshot: { workspaces: [], sessions: [{ id: 'p1', title: 'Main pane', kind: 'claude' }], theme: 'dark' } as unknown as Parameters<Store['dispatch']>[0] extends { kind: 'snapshot'; snapshot: infer S } ? S : never,
    });
    store.dispatch({
      kind: 'shell',
      shell: {
        version: '0.7.0', dialogOpen: false, panes: [], entry: counts, workspaces: [],
        status: { machine: '', panes: '1', running: '1', updateHelp: '', setup: false, chipsTitle: '', chipsTooltip: '' },
        setupNeeded: false,
      } as unknown as ShellModel,
    });

    const services = { bridge: { call: () => Promise.resolve(null) }, store, t } as unknown as AppServices;

    // Disabled by default: third sidebar tab and pane band stay hidden
    const sidebarOff = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(Sidebar)));
    expect(sidebarOff).not.toContain('data-testid="sidebar-tab-loops"');
    const bandOff = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopBand, { paneId: 'p1' })));
    expect(bandOff).toBe('');

    // Enable loops and push records
    store.dispatch({ kind: 'loops', enabled: true, loops: [active, guarded] });
    expect(store.getState().loops.enabled).toBe(true);
    expect(store.getState().loops.loops).toHaveLength(2);

    const sidebarOn = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(Sidebar)));
    expect(sidebarOn).toContain('data-testid="sidebar-tab-loops"');
    expect(sidebarOn).toContain('data-testid="sidebar-tab-loops-badge"');
    // MC-244: loops are official from 0.7.0, so the loops tab carries no beta badge (the bots tab, still a beta, keeps its own).
    const loopsTab = sidebarOn.slice(sidebarOn.indexOf('data-testid="sidebar-tab-loops"'));
    expect(loopsTab).toMatch(/^[^]*?sidebar-tab-label[^]*?sidebar-tab-loops-badge/);
    expect(loopsTab.slice(0, loopsTab.indexOf('sidebar-tab-loops-badge'))).not.toContain('beta-badge');

    const tabHtml = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopTab, { search: '', selectedLoopId: 'loop-run' })));
    expect(tabHtml).toContain('data-testid="sidebar-loop-group-waiting"');
    expect(tabHtml).toContain('data-testid="sidebar-loop-group-running"');
    expect(tabHtml).toContain('CI 초록불까지');
    expect(tabHtml).toContain('리뷰 반영');

    const detailHtml = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop: guarded })));
    // MC-128: a loop whose criteria were green at the start asks for a new test, and a guard git could not run says so.
    const green = makeLoop({
      id: 'loop-green', requireNewTest: true, baseline: { at: 't', passed: ['c1'], failed: [] },
      guard: { protectedFiles: 0, touched: [], testsAtStart: 10, testsNow: 10, skipsAdded: 0, flags: ['noNewTest'], unavailable: false },
    });
    const greenHtml = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop: green })));
    expect(greenHtml).toContain('data-testid="loop-criterion-new-test"');
    expect(greenHtml).toContain('새 테스트 없음');
    const unrunnable = makeLoop({ id: 'loop-unrunnable', state: 'failed', stopReason: 'criterionUnrunnable', finishedAt: 't' });
    expect(renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop: unrunnable })))).toContain('기준을 실행할 수 없음');
    // MC-132: a loop paused by a check that ran out of time says so, and a flaky check shows on its round.
    const timedOut = makeLoop({
      id: 'loop-timeout', state: 'paused', pauseReason: 'checkTimedOut',
      iterations: [{ n: 1, kind: 'build', outcome: 'stopped', failed: [], changedFiles: 0, added: 0, removed: 0, costUsd: 0, flaky: ['c1'] }],
    });
    const timedOutHtml = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop: timedOut })));
    expect(timedOutHtml).toContain('확인 시간 초과로 멈춤');
    expect(timedOutHtml).toContain('data-testid="loop-iteration-flaky"');
    expect(timedOutHtml).toContain('흔들린 확인 1개');
    const noGit = makeLoop({ id: 'loop-nogit', guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [], unavailable: true, unavailableReason: 'noGit' } });
    expect(renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop: noGit })))).toContain('꺼짐 (git 없음)');
    expect(detailHtml).toContain('data-testid="loop-guard-card"');
    expect(detailHtml).toContain('src/foo.test.ts');
    // MC-130: the chips say the check in words; no evidence-level badge.
    expect(detailHtml).not.toContain('loop-criterion-level');
    expect(detailHtml).toContain('창에서 보기');

    const bandOn = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopBand, { paneId: 'p1' })));
    expect(bandOn).toContain('data-testid="pane-loop-band"');
    expect(bandOn).toContain('CI 초록불까지');
    expect(bandOn).toContain('반복 2/10');
    expect(bandOn).toContain('단위 테스트');
    expect(bandOn).toContain('루프 보기');
    expect(bandOn).toContain('멈추기');
  });

  it('MC-137, MC-138: the detail says what was improved, taken back and judged, and a missing judgement is not a pass', () => {
    const store = new Store();
    const services = { bridge: { call: () => Promise.resolve(null) }, store, t: (key: string) => key } as unknown as AppServices;
    const draw = (loop: LoopRecord) =>
      renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop })));
    const improvement = { round: 1, startedAt: '2026-11-29T03:00:00Z', finishedAt: '2026-11-29T03:01:00Z', changedFiles: 2, added: 5, removed: 1, costUsd: 0.1 };
    const html = draw(makeLoop({
      state: 'passed', stopReason: 'passed', judge: 'auto', improveEnd: 'rounds',
      improvements: [
        { ...improvement, lens: 'security', outcome: 'kept', runId: 'r1' },
        { ...improvement, lens: 'ux', outcome: 'reverted', failed: ['c1'], flags: ['testsRemoved'] },
      ],
      judgements: [
        { at: '2026-11-29T03:02:00Z', verdict: 'notMet', reason: '첫째 이유 <script>', agent: 'codex', model: 'gpt', costUsd: 0.2 },
        { at: '2026-11-29T03:05:00Z', verdict: 'met', reason: '둘째 이유', agent: 'claude', sameAgent: true, costUsd: 0.2 },
      ],
    }));
    expect(html.match(/data-testid="loop-improvement"/g)).toHaveLength(2);
    expect(html).toContain('loop.ui.improve.outcome.kept');
    expect(html).toContain('loop.ui.improve.outcome.reverted');
    expect(html).toContain('loop.ui.guard.testsRemoved');
    expect(html).toContain('loop.ui.improve.end.rounds');
    expect(html).toContain('Codex · gpt');
    expect(html).toContain('loop.ui.judge.sameAgent');
    // The newest judgement first, its words as words.
    expect(html.indexOf('둘째 이유')).toBeLessThan(html.indexOf('첫째 이유'));
    expect(html).not.toContain('<script>');

    const missing = draw(makeLoop({ state: 'passed', judge: 'auto', judgements: [{ at: 't', verdict: 'unavailable', reason: 'nobody', costUsd: 0 }] }));
    expect(missing).toContain('loop.ui.judge.unavailable');
    expect(missing).not.toContain('loop.ui.judge.met');
    expect(verdictChip({ verdict: 'unavailable' }, t).tone).toBe('wait');
    // A loop that asked for neither shows neither.
    const plain = draw(makeLoop());
    expect(plain).not.toContain('loop-judgements');
    expect(plain).not.toContain('loop-improvements');
    expect(improvementChip({ outcome: 'kept' }, t).tone).toBe('done');
    for (const pauseReason of ['checkTimedOut', 'judgeRejected', 'restoreFailed', 'filesChanged']) {
      expect(pauseReasonWords({ state: 'paused', pauseReason }, ((key: string) => key) as never)).toBe('loop.ui.pause.' + pauseReason);
    }
    expect(pauseReasonWords({ state: 'running', pauseReason: 'judgeRejected' }, t)).toBe('');
  });

  describe('MC-141: what a running loop does now', () => {
    const words = ((key: string, args?: Record<string, unknown>) => key + (args ? JSON.stringify(args) : '')) as never;
    const at = Date.parse('2026-11-29T10:08:12Z');
    const checking = (over: Partial<LoopRecord> = {}) => makeLoop({
      state: 'running', phase: 'verify', bot: 'cloud', judge: 'auto', improve: { lenses: ['security'], rounds: 1 },
      progress: {
        step: 'check', since: '2026-11-29T09:51:24Z',
        checks: [
          { id: 'c1', state: 'passed', durationMs: 4000 },
          { id: 'c2', state: 'running', startedAt: '2026-11-29T10:00:00Z', line: 'test a_test ... <ok>' },
          { id: 'c3', state: 'waiting' },
        ],
      },
      ...over,
    });

    it('says the step, the check that runs and for how long', () => {
      expect(progressWords(checking(), words)).toBe('loop.ui.progress.check{"done":1,"total":3}');
      expect(progressLine(checking(), words, at)).toContain('loop.ui.duration.minutes{\\"n\\":8}');
      expect(progressLine(checking(), t, at)).not.toBe('');
      expect(progressWords(checking({ progress: { step: 'judge', since: '', agent: 'codex' } }), words)).toContain('Codex');
      expect(progressWords(checking({ progress: { step: 'recheck', since: '' } }), words)).toBe('loop.ui.progress.recheck');
      for (const step of ['prepare', 'baseline', 'build', 'repair', 'improve']) {
        expect(progressWords(checking({ progress: { step, since: '' } }), words)).toContain('loop.ui.progress.' + step);
      }
      // A loop that is not running, or an app that does not tell, says nothing rather than something old.
      expect(progressWords(checking({ state: 'paused' }), words)).toBe('');
      expect(progressLine(makeLoop(), words, at)).toBe('');
      expect(loopRowText(checking(), t, at).detail).toContain(progressLine(checking(), t, at));
    });

    it('marks the stage it is at; an improvement being checked is still the improving', () => {
      const stages = (loop: LoopRecord) => loopStages(loop).map((s) => s.stage + ':' + s.at).join(' ');
      expect(stages(checking())).toBe('prepare:done baseline:done work:done check:now judge:later improve:later');
      const improving = [{ round: 1, lens: 'security', startedAt: '', outcome: 'running', changedFiles: 0, added: 0, removed: 0, costUsd: 0 }];
      expect(stages(checking({ improvements: improving }))).toContain('check:done judge:done improve:now');
      expect(progressWords(checking({ improvements: improving }), words)).toContain('loop.ui.lens.security');
      expect(stages(makeLoop({ bot: null, progress: { step: 'build', since: '' } }))).toBe('baseline:done work:now check:later');
      expect(stages(makeLoop())).not.toContain('now');
    });

    it('draws each check, the running one with its newest line', () => {
      const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t: words } as unknown as AppServices;
      const draw = (loop: LoopRecord) => renderToStaticMarkup(createElement(
        ServicesContext.Provider, { value: services }, createElement(LoopProgressCard, { loop, onOpenBot: () => {} }),
      ));
      const html = draw(checking());
      expect(html.match(/data-testid="loop-progress-check"/g)).toHaveLength(3);
      expect(html).toContain('test a_test ... &lt;ok&gt;');
      expect(html).toContain('loop.ui.progress.state.waiting');
      expect(draw(makeLoop())).toBe('');
      // The chips of the round before stay out of the way while a round runs.
      const detail = (loop: LoopRecord) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop })));
      expect(detail(checking())).not.toContain('data-testid="loop-criterion-chip"');
      expect(detail(checking({ progress: { step: 'judge', since: '' } }))).toContain('data-testid="loop-criterion-chip"');
    });

    it('counts seconds, then minutes and seconds, then hours', () => {
      expect(formatElapsed(42_000, words)).toBe('loop.ui.progress.seconds{"n":42}');
      expect(formatElapsed(492_000, words)).toBe('loop.ui.progress.minutesSeconds{"m":8,"s":12}');
      expect(formatElapsed(3_780_000, words)).toBe('loop.ui.duration.hoursMinutes{"h":1,"m":3}');
      expect(formatElapsed(-5, words)).toBe('loop.ui.progress.seconds{"n":0}');
    });
  });

  it('MC-145: a merged loop offers no merge; one whose bot is gone says so', () => {
    const iteration: LoopIteration = { n: 1, kind: 'build', runId: 'r1', startedAt: '', finishedAt: '', outcome: 'passed', failed: [], changedFiles: 2, added: 1, removed: 0, costUsd: 0 };
    const passed = { bot: 'cloud', state: 'passed' as const, mergedCommit: null, iterations: [iteration] };
    expect(loopReview({ ...passed, iterations: [{ ...iteration, changedFiles: 0 }] }, true), 'MC-153: nothing changed').toBeNull();
    expect(loopReview(passed, true)).toBe('open');
    expect(loopReview(passed, false)).toBe('closed');
    expect(loopReview({ ...passed, mergedCommit: 'abc' }, true)).toBe('merged');
    expect(loopReview({ ...passed, mergedCommit: 'abc' }, false)).toBe('merged');
    expect(loopReview({ ...passed, bot: null }, true)).toBeNull();
    expect(loopReview({ ...passed, state: 'failed' }, true)).toBeNull();

    const store = new Store();
    store.dispatch({
      kind: 'snapshot',
      snapshot: { workspaces: [], sessions: [{ id: 'p1', title: 'Bot', kind: 'claude' }], theme: 'dark' } as unknown as Parameters<Store['dispatch']>[0] extends { kind: 'snapshot'; snapshot: infer S } ? S : never,
    });
    const services = { bridge: { call: () => Promise.resolve(null) }, store, t: (key: string) => key } as unknown as AppServices;
    const draw = (loop: LoopRecord) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop })));
    const button = 'data-testid="loop-detail-review-open"';
    expect(draw(makeLoop({ state: 'passed', bot: 'cloud' }))).toContain(button);
    const merged = draw(makeLoop({ state: 'passed', bot: 'cloud', mergedCommit: '7ca7005f61a4' }));
    expect(merged).not.toContain(button);
    expect(merged).toContain('loop.ui.detail.merged');
    expect(draw(makeLoop({ state: 'passed', bot: 'cloud', paneId: 'gone' }))).not.toContain(button);

    // MC-191: beside merging, the changes can be discarded; a loop that failed with changes too.
    expect(offersDiscard(passed, true)).toBe(true);
    expect(offersDiscard({ ...passed, state: 'failed' }, true)).toBe(true);
    expect(offersDiscard({ ...passed, state: 'running' }, true)).toBe(false);
    expect(offersDiscard(passed, false)).toBe(false);
    expect(offersDiscard({ ...passed, mergedCommit: 'abc' }, true)).toBe(false);
    expect(offersDiscard({ ...passed, bot: null }, true)).toBe(false);
    expect(offersDiscard({ ...passed, iterations: [] }, true)).toBe(false);
    const discard = /data-testid="loop-discard"/g;
    expect(draw(makeLoop({ state: 'passed', bot: 'cloud' })).match(discard)).toHaveLength(1);
    expect(draw(makeLoop({ state: 'failed', bot: 'cloud' })).match(discard)).toHaveLength(1);
    expect(merged).not.toMatch(discard);
  });

  it('MC-203: a finished loop merges from its report, then closes once merged', () => {
    const status = { known: true, busy: false, ahead: 0, changed: 0 };
    expect(loopMergeAction(null)).toBeNull();
    expect(loopMergeAction({ ...status, known: false, ahead: 2 })).toBeNull();
    expect(loopMergeAction({ ...status, busy: true, ahead: 2 })).toBeNull();
    expect(loopMergeAction(status)).toBeNull();
    expect(loopMergeAction({ ...status, ahead: 2 })).toBe('merge');
    expect(loopMergeAction({ ...status, ahead: 2, changed: 1 })).toBe('commitMerge');
    expect(loopMergeAction({ ...status, changed: 3 })).toBe('commitMerge');

    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t: (key: string) => key } as unknown as AppServices;
    const hero = (loop: LoopRecord, paneOpen: boolean, extra: Record<string, unknown> = {}) => renderToStaticMarkup(createElement(
      ServicesContext.Provider, { value: services },
      createElement(LoopFinishBar, {
        loop, report: buildLoopReport(loop, null, paneOpen), onViewPane: () => {},
        onMerge: () => {}, onCloseLoop: () => {}, baseBranch: 'main', ...extra,
      }),
    ));
    const open = makeLoop({ state: 'passed', bot: 'cloud' });
    const merge = 'data-testid="loop-merge"';
    expect(hero(open, true, { mergeAction: 'merge' })).toContain('loop.ui.detail.merge<');
    expect(hero(open, true, { mergeAction: 'commitMerge' })).toContain('loop.ui.detail.commitMerge');
    // The merge is the bar's one primary button, last as the dialogs' are; viewing the changes leads when there is nothing to merge.
    const withMerge = hero(open, true, { mergeAction: 'merge' });
    expect(withMerge.match(/loop-btn primary/g)).toHaveLength(1);
    expect(withMerge).toMatch(/class="loop-btn" data-testid="loop-detail-review-open"/);
    const noMerge = hero(open, true, { mergeAction: null });
    expect(noMerge).not.toContain(merge);
    expect(noMerge).toMatch(/class="loop-btn primary" data-testid="loop-detail-review-open"/);
    expect(hero(open, true, { mergeAction: 'merge' })).not.toContain('data-testid="loop-close-loop"');

    const merged = makeLoop({ state: 'passed', bot: 'cloud', mergedCommit: '7ca7005f61a4' });
    const closed = hero(merged, false, { mergeAction: 'merge' });
    expect(closed).toContain('data-testid="loop-close-loop"');
    expect(closed).toContain('loop.ui.detail.closeLoop');
    expect(closed).not.toContain(merge);
    expect(hero(merged, false, { onCloseLoop: undefined })).not.toContain('data-testid="loop-close-loop"');
  });

  it('MC-231: a finished loop tells what it was for, what it did and what changed, and its row says where the work is', () => {
    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t: (key: string) => key } as unknown as AppServices;
    const draw = (loop: LoopRecord) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop })));
    const html = draw(makeLoop({ state: 'passed', bot: 'cloud', mergedCommit: '7ca7005f61a4' }));
    const places = ['loop-final-title', 'loop-detail-goal', 'loop-final-did', 'loop-final-changed', 'loop-metric-cards', 'loop-close-loop']
      .map((id) => html.indexOf(`data-testid="${id}"`));
    expect(places.every((at) => at >= 0)).toBe(true);
    expect([...places].sort((a, b) => a - b)).toEqual(places);
    // A loop still running, or one that failed, has nothing to merge and finish; a failed one still has its report.
    const running = draw(makeLoop({ state: 'running' }));
    expect(running).not.toContain('loop-final-title');
    expect(running).not.toContain('class="loop-finish"');
    const failed = draw(makeLoop({ state: 'failed', bot: 'cloud' }));
    expect(failed).toContain('loop-final-title');
    expect(failed).not.toContain('class="loop-finish"');
    expect(failed).toContain('data-testid="loop-forget"');
    // Passed in the pane's own folder: nothing to merge, so it is finished at once.
    expect(draw(makeLoop({ state: 'passed', bot: null }))).toContain('data-testid="loop-close-loop"');

    const t = (key: string) => key;
    expect(rowChip(makeLoop({ state: 'passed', bot: 'cloud' }), true, t).label).toBe('loop.ui.state.mergeWaiting');
    expect(rowChip(makeLoop({ state: 'passed', bot: 'cloud', mergedCommit: 'abc' }), false, t).label).toBe('loop.ui.state.merged');
    expect(rowChip(makeLoop({ state: 'passed', bot: null }), true, t).label).toBe('loop.ui.state.passed');
    expect(rowChip(makeLoop({ state: 'running' }), true, t).label).toBe('loop.ui.state.running');
  });

  it('MC-207: a pane is a loop\'s own bot when that loop made it; the newest such loop wins', () => {
    const older = makeLoop({ id: 'old', bot: 'cloud', paneId: 'p1', startedAt: '2026-12-01T00:00:00Z' });
    const newer = makeLoop({ id: 'new', bot: 'cloud', paneId: 'p1', startedAt: '2026-12-02T00:00:00Z' });
    const inPane = makeLoop({ id: 'pane', bot: null, paneId: 'p1' });
    expect(loopOfBotPane([older, newer, inPane], 'p1')?.id).toBe('new');
    expect(loopOfBotPane([newer, older], 'p1')?.id).toBe('new');
    // A loop run in an ordinary pane does not make that pane its bot.
    expect(loopOfBotPane([inPane], 'p1')).toBeUndefined();
    expect(loopOfBotPane([older], 'p2')).toBeUndefined();
  });

  it('MC-208: a loop the person stopped goes on from its report while its pane is there', () => {
    const stopped = makeLoop({ state: 'stopped', stopReason: 'person', bot: 'cloud' });
    expect(loopContinues(stopped, true)).toBe(true);
    expect(loopContinues({ ...stopped, state: 'failed', stopReason: 'repairEnded' }, true)).toBe(true);
    expect(loopContinues(stopped, false)).toBe(false);
    expect(loopContinues({ ...stopped, stopReason: 'paneClosed' }, true)).toBe(false);
    expect(loopContinues({ ...stopped, state: 'failed', stopReason: 'sameFailure' }, true)).toBe(false);
    expect(loopContinues({ ...stopped, state: 'passed', stopReason: 'passed' }, true)).toBe(false);
    // MC-456: one that used all its rounds runs again (다시 돌리기) with as many rounds as it started with.
    const outOfRounds = { ...stopped, state: 'failed' as const, stopReason: 'maxIterations' as const };
    expect(loopContinues(outOfRounds, true)).toBe(true);
    expect(loopRunsAgain(outOfRounds, true)).toBe(true);
    expect(loopRunsAgain({ ...stopped, state: 'failed', stopReason: 'repairEnded' }, true)).toBe(false);
    expect(loopRunsAgain(outOfRounds, false)).toBe(false);
    expect(loopRunsAgain({ ...outOfRounds, completedAt: '2026-12-17T00:00:00Z' }, true)).toBe(false);
    expect(roundsPerRun({ limits: { ...outOfRounds.limits, maxIterations: 10 } })).toBe(10);
    expect(roundsPerRun({ limits: { ...outOfRounds.limits, maxIterations: 20 }, roundBudget: 10 })).toBe(10);

    const store = new Store();
    store.dispatch({
      kind: 'snapshot',
      snapshot: { workspaces: [], sessions: [{ id: 'p1', title: 'Bot', kind: 'claude' }], theme: 'dark' } as unknown as Parameters<Store['dispatch']>[0] extends { kind: 'snapshot'; snapshot: infer S } ? S : never,
    });
    const services = { bridge: { call: () => Promise.resolve(null) }, store, t: (key: string) => key } as unknown as AppServices;
    const draw = (loop: LoopRecord) => renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, createElement(LoopDetail, { loop })));
    expect(draw({ ...stopped, paneId: 'p1' })).toContain('data-testid="loop-continue"');
    expect(draw({ ...stopped, paneId: 'gone' })).not.toContain('data-testid="loop-continue"');
    expect(draw({ ...stopped, paneId: 'p1', state: 'passed', stopReason: 'passed' })).not.toContain('data-testid="loop-continue"');
  });

  it('MC-206: a merge refused for a conflict says so, and the bot can be asked to resolve it before merging again', () => {
    const status = { known: true, busy: false, ahead: 2, changed: 0, conflict: false };
    expect(loopOffersResolve(null)).toBe(false);
    expect(loopOffersResolve(status)).toBe(false);
    expect(loopOffersResolve({ ...status, conflict: true })).toBe(true);
    expect(loopOffersResolve({ ...status, conflict: true, busy: true })).toBe(false);
    // Merged with git after all: nothing is left to resolve.
    expect(loopOffersResolve({ ...status, conflict: true, ahead: 0 })).toBe(false);

    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t: (key: string) => key } as unknown as AppServices;
    const loop = makeLoop({ state: 'passed', bot: 'cloud' });
    const hero = (extra: Record<string, unknown>) => renderToStaticMarkup(createElement(
      ServicesContext.Provider, { value: services },
      createElement(LoopFinishBar, {
        loop, report: buildLoopReport(loop, null, true), onViewPane: () => {}, onMerge: () => {}, mergeAction: 'merge', ...extra,
      }),
    ));
    const conflicted = hero({ onResolve: () => {}, mergeNote: 'loop.ui.detail.conflict' });
    expect(conflicted).toMatch(/class="loop-btn primary" data-testid="loop-resolve"/);
    expect(conflicted).toMatch(/class="loop-btn" data-testid="loop-merge"/);
    expect(conflicted).toContain('loop.ui.detail.mergeAgain');
    expect(conflicted.match(/loop-btn primary/g)).toHaveLength(1);
    expect(conflicted).toContain('data-testid="loop-merge-note"');
    // While the bot works in its pane the merge waits.
    const working = hero({ mergeBlocked: true, mergeNote: 'loop.ui.merge.now.resolving' });
    expect(working).not.toContain('data-testid="loop-resolve"');
    expect(working).toMatch(/data-testid="loop-merge" data-action="merge" disabled=""/);
    expect(working).toContain('loop.ui.merge.now.resolving');
    expect(hero({})).not.toContain('data-testid="loop-merge-note"');
  });

  it('MC-248: a conflict is a step of the loop: the bot resolves, the criteria are checked again, then it merges', () => {
    const t = (key: string, vars?: Record<string, unknown>) => (vars ? `${key}${JSON.stringify(vars)}` : key);
    const step = (stage: 'resolving' | 'checking' | 'repairing' | 'merging' | 'stuck', extra: Record<string, unknown> = {}) =>
      makeLoop({ state: 'passed', bot: 'cloud', mergeStep: { stage, attempt: 1, startedAt: '2026-12-05T00:00:00Z', ...extra } });
    expect(MERGE_ATTEMPTS).toBe(3);
    expect(mergeStepActive(makeLoop({ state: 'passed', bot: 'cloud' }))).toBe(false);
    expect(mergeStepActive(step('resolving'))).toBe(true);
    expect(mergeStepActive(step('stuck'))).toBe(false);
    expect(mergeStepLine(makeLoop({ state: 'passed' }), 'main', t)).toBeNull();
    expect(mergeStepLine(step('resolving'), 'main', t)).toBe('loop.ui.merge.now.resolving{"base":"main","attempt":1,"max":3}');
    expect(mergeStepLine(step('merging'), 'dev', t)).toBe('loop.ui.merge.now.merging{"base":"dev"}');
    // A repair says which criteria failed, by their titles.
    const repairing = step('repairing', { attempt: 2, failed: ['c1'] });
    expect(mergeStepLine(repairing, 'main', t)).toContain('loop.ui.merge.failed');
    expect(mergeStepLine(step('stuck', { note: 'appClosed' }), 'main', t)).toBe('loop.ui.merge.stuck{"reason":"loop.ui.merge.appClosed"}');
    expect(mergeStepLine(step('stuck', { note: 'no luck' }), 'main', t)).toBe('loop.ui.merge.stuck{"reason":"no luck"}');
    // The row says the bot is at the conflict while the step runs; once stuck it waits to be merged again.
    expect(rowChip(step('checking'), true, t).label).toBe('loop.ui.merge.chip');
    expect(rowChip(step('stuck'), true, t).label).toBe('loop.ui.state.mergeWaiting');
    // MC-352: a passed loop whose merge step checks the criteria again shows that progress (it ran unseen before), nothing otherwise.
    const progress = { step: 'check', since: '2026-12-05T00:00:00Z', checks: [{ id: 'c1', state: 'running' }] };
    expect(progressShown(step('checking'))).toBe(true);
    expect(progressShown(step('resolving'))).toBe(false);
    expect(progressWords({ ...step('checking'), progress } as LoopRecord, t)).toBe('loop.ui.progress.check{"done":0,"total":1}');
    expect(progressWords({ ...step('stuck'), progress } as LoopRecord, t)).toBe('');

    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t: (key: string) => key } as unknown as AppServices;
    const hero = (loop: LoopRecord) => renderToStaticMarkup(createElement(
      ServicesContext.Provider, { value: services },
      createElement(LoopFinishBar, { loop, report: buildLoopReport(loop, null, true), onViewPane: () => {}, onMerge: () => {}, mergeAction: 'merge' }),
    ));
    const checking = hero(step('checking', { attempt: 1 }));
    expect(checking).toContain('data-testid="loop-merge-step" data-stage="checking"');
    expect(checking).toMatch(/<li class="done" data-stage="resolving">/);
    expect(checking).toMatch(/<li class="now" aria-current="step" data-stage="checking">/);
    expect(checking).toMatch(/<li class="later" data-stage="merging">/);
    expect(hero(makeLoop({ state: 'passed', bot: 'cloud' }))).not.toContain('loop-merge-step');
  });

  it('MC-466: the merge runs on a track: done stages checked, the running one live with its time, skipped ones struck, then the tidy-up', () => {
    const step = (stage: 'resolving' | 'checking' | 'repairing' | 'merging' | 'stuck', extra: Record<string, unknown> = {}) =>
      ({ stage, attempt: 2, startedAt: '2026-12-05T00:00:00Z', ...extra }) as LoopRecord['mergeStep'];
    expect(MERGE_TRACK_STAGES).toEqual(['resolving', 'checking', 'repairing', 'merging', 'cleaning']);
    expect(mergeTrackStates(null, false, false)).toBeNull();
    expect(mergeTrackStates(step('repairing'), false, false)).toEqual({
      resolving: 'done', checking: 'done', repairing: 'now', merging: 'later', cleaning: 'later',
    });
    // A stuck step that kept failing criteria stopped while repairing; one stuck elsewhere marks no stage.
    expect(mergeTrackStates(step('stuck', { failed: ['c1'] }), false, false)?.repairing).toBe('fail');
    expect(Object.values(mergeTrackStates(step('stuck'), false, false) ?? {})).toEqual(['later', 'later', 'later', 'later', 'later']);
    // No conflict: the first three are skipped, the merge runs, then the tidy-up after it.
    expect(mergeTrackStates(null, true, false)).toEqual({
      resolving: 'skip', checking: 'skip', repairing: 'skip', merging: 'now', cleaning: 'later',
    });
    expect(mergeTrackStates(null, false, true)).toEqual({
      resolving: 'skip', checking: 'skip', repairing: 'skip', merging: 'done', cleaning: 'now',
    });
    expect(mergeTrackStates(null, false, true, true)?.resolving).toBe('done');

    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t: (key: string) => key } as unknown as AppServices;
    const bar = (loop: LoopRecord, extra: Record<string, unknown> = {}) => renderToStaticMarkup(createElement(
      ServicesContext.Provider, { value: services },
      createElement(LoopFinishBar, {
        loop, report: buildLoopReport(loop, null, true), onViewPane: () => {}, onMerge: () => {}, onCloseLoop: () => {}, mergeAction: 'merge', ...extra,
      }),
    ));
    // Checking again: the activity line says it, with one pip per criterion.
    const checks = [{ id: 'a', state: 'passed' }, { id: 'b', state: 'running' }, { id: 'c', state: 'waiting' }];
    const checking = bar(makeLoop({
      state: 'passed', bot: 'cloud', mergeStep: step('checking'),
      progress: { step: 'check', since: '2026-12-05T00:00:00Z', checks },
    }), { mergeNote: 'loop.ui.merge.now.checking' });
    expect(checking).toContain('data-testid="loop-merge-note"');
    expect(checking).toContain('loop.ui.merge.now.checking');
    expect(checking.match(/class="loop-merge-pip /g)).toHaveLength(3);
    expect(checking).toContain('loop-merge-pip ok');
    expect(checking).toContain('loop-merge-pip run');
    expect(checking.match(/data-testid="loop-merge-note"/g)).toHaveLength(1);
    // Repairing says which attempt it is.
    expect(bar(makeLoop({ state: 'passed', bot: 'cloud', mergeStep: step('repairing') }))).toContain('loop.ui.merge.attempt');
    // The person's merge with no conflict shows the track at once.
    const merging = bar(makeLoop({ state: 'passed', bot: 'cloud' }), { merging: true });
    expect(merging).toMatch(/<li class="skip" data-stage="resolving">.*loop\.ui\.merge\.skipped/);
    expect(merging).toMatch(/<li class="now" aria-current="step" data-stage="merging">/);
    expect(merging).toContain('loop.ui.merge.now.merging');
    // Merged, the tidy-up runs: the track stays with 정리 live; once it ends the track goes.
    const merged = makeLoop({ state: 'passed', bot: 'cloud', mergedCommit: '7ca7005f61a4' });
    const cleaning = bar({ ...merged, cleaning: true });
    expect(cleaning).toMatch(/<li class="now" aria-current="step" data-stage="cleaning">/);
    expect(cleaning).toContain('loop.ui.merge.cleaning');
    expect(bar(merged)).not.toContain('loop-merge-step');
  });

  it('MC-468: 루프 완료 pressed during the tidy-up says it waits and cannot be pressed again', () => {
    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t: (key: string) => key } as unknown as AppServices;
    const merged = makeLoop({ state: 'passed', bot: 'cloud', mergedCommit: '7ca7005f61a4' });
    const bar = (loop: LoopRecord) => renderToStaticMarkup(createElement(
      ServicesContext.Provider, { value: services },
      createElement(LoopFinishBar, { loop, report: buildLoopReport(loop, null, true), onViewPane: () => {}, onCloseLoop: () => {} }),
    ));
    const idle = bar(merged);
    expect(idle).toMatch(/data-testid="loop-close-loop" title="loop\.ui\.detail\.closeLoopHelp"/);
    expect(idle).not.toContain('data-waiting');
    // Cleaning, not yet pressed: it can still be pressed, and its help says it waits for the tidy-up.
    expect(bar({ ...merged, cleaning: true })).toMatch(/data-testid="loop-close-loop" title="loop\.ui\.detail\.closeLoopWaitingHelp"/);
    const waiting = bar({ ...merged, cleaning: true, completing: true });
    expect(waiting).toMatch(/data-testid="loop-close-loop" data-waiting="cleaning" disabled="" aria-busy="true"/);
    expect(waiting).toContain('loop.ui.detail.closeLoopWaiting<');
    expect(waiting).toContain('loop-btn-spinner');
    const completing = bar({ ...merged, completing: true });
    expect(completing).toContain('data-waiting="completing"');
    expect(completing).toContain('loop.ui.detail.closeLoopCompleting');
  });

  it('MC-467: after the merge the main agent can be asked to release, and a project with no release task says so', () => {
    expect(hasReleaseTask([])).toBe(false);
    expect(hasReleaseTask([{ id: 'npm:test', name: 'test' }])).toBe(false);
    expect(hasReleaseTask([{ id: 'npm:release', name: 'release' }])).toBe(true);
    expect(hasReleaseTask([{ id: 'make:x', name: 'x', description: 'Deploy to prod' }])).toBe(true);
    expect(hasReleaseTask([{ id: 'run:배포', name: '배포' }])).toBe(true);

    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t: (key: string) => key } as unknown as AppServices;
    const merged = makeLoop({ state: 'passed', bot: 'cloud', mergedCommit: '7ca7005f61a4' });
    const bar = (extra: Record<string, unknown>) => renderToStaticMarkup(createElement(
      ServicesContext.Provider, { value: services },
      createElement(LoopFinishBar, { loop: merged, report: buildLoopReport(merged, null, true), onViewPane: () => {}, onCloseLoop: () => {}, ...extra }),
    ));
    const offered = bar({ onRequestRelease: () => {}, onOpenGit: () => {}, releaseNote: 'loop.ui.finish.noReleaseTask' });
    // The release is the step now: its button leads, 루프 완료 waits behind it.
    expect(offered).toMatch(/class="loop-btn primary" data-testid="loop-handoff-release"/);
    expect(offered).toMatch(/class="loop-btn" data-testid="loop-close-loop"/);
    expect(offered.match(/loop-btn primary/g)).toHaveLength(1);
    expect(offered).toContain('data-testid="loop-release-note"');
    expect(offered).not.toContain('data-testid="loop-handoff-tasks"');
    // Not offered (a remote workspace, or not merged): 루프 완료 leads as before.
    expect(bar({ onOpenGit: () => {} })).not.toContain('loop-handoff-release');
  });

  it('MC-138: the sheet says where the goal and changes go, unless nobody judges', () => {
    const services = { bridge: { call: () => Promise.resolve(null) }, store: new Store(), t: (key: string) => key } as unknown as AppServices;
    const draw = (after = defaultAfter) => renderToStaticMarkup(createElement(
      ServicesContext.Provider, { value: services }, createElement(LoopAfterFields, { after, busy: false, onChange: () => {} }),
    ));
    expect(draw()).toContain('data-testid="loop-create-judge-note"');
    expect(draw({ ...defaultAfter, judge: 'off' })).not.toContain('data-testid="loop-create-judge-note"');
    expect(draw().match(/data-testid="loop-create-lens-/g)).toHaveLength(loopLenses.length);
    expect(draw()).toContain('data-testid="loop-create-rubric"');
    expect(draw()).toContain(`maxLength="${RUBRIC_CHARS}"`);
    expect(draw({ ...defaultAfter, judge: 'off' })).not.toContain('data-testid="loop-create-rubric"');
  });

  it('MC-139: the dev host starts what the sheet sends: a workspace, with what follows a pass', async () => {
    const bridge = new Bridge(devHost());
    await bridge.call('loopSetEnabled', { on: true });
    const workspaceId = (await bridge.call<LoopRecord>('loopDraft', { paneId: 's1', goal: 'g' })).workspaceId;
    const form = formFromDraft(await bridge.call<LoopRecord>('loopDraft', { workspaceId, goal: 'Ship it' }), 'Ship it');
    const built = buildWorkspaceLoopStartArgs({ workspaceId, agent: 'claude', model: '' }, form);
    if (!built.ok) throw new Error(built.errorKey);
    const started = await bridge.call<LoopRecord>('loopStart', { ...built.args });
    expect(started).toMatchObject({ workspaceId, state: 'running', judge: 'auto', improve: { rounds: 1 } });
    expect(started.bot).toBeTruthy();
  });

  it('serves fake loops and loop actions in devHost', async () => {
    const bridge = new Bridge(devHost());
    const list = await bridge.call<{ enabled: boolean; loops: LoopRecord[] }>('loopList', {});
    expect(list.enabled).toBe(false);
    await bridge.call('loopSetEnabled', { on: true });
    expect(list.loops.length).toBeGreaterThanOrEqual(2);

    const draft = await bridge.call<LoopRecord>('loopDraft', { paneId: 's1', goal: 'Fix lint' });
    expect(draft.state).toBe('draft');
    expect(draft.criteria.length).toBeGreaterThanOrEqual(1);

    const pausing = await bridge.call<LoopRecord>('loopPause', { id: 'loop-ci-214' });
    expect([pausing.state, pausing.pausing]).toEqual(['running', true]);
    const resumed = await bridge.call<LoopRecord>('loopResume', { id: 'loop-ci-214' });
    expect([resumed.state, resumed.pausing]).toEqual(['running', false]);
    const stopped = await bridge.call<LoopRecord>('loopStop', { id: 'loop-ci-214' });
    expect(stopped.state).toBe('stopped');
    // MC-249: 루프 완료 keeps the loop in 완료; only 지우기 takes it away.
    expect(await bridge.call('loopComplete', { id: 'loop-ci-214' })).toEqual({ completed: true, forgotten: true });
    const kept = await bridge.call<{ enabled: boolean; loops: LoopRecord[] }>('loopList', {});
    expect(kept.loops.find((l) => l.id === 'loop-ci-214')?.completedAt).toBeTruthy();
    expect(await bridge.call('loopDelete', { ids: ['loop-ci-214'] })).toEqual({ deleted: 1 });
    const after = await bridge.call<{ enabled: boolean; loops: LoopRecord[] }>('loopList', {});
    expect(after.loops.some((l) => l.id === 'loop-ci-214')).toBe(false);
  });

  // PR #35 review: the gates and edges the first cut left untested.
  describe('review follow-ups', () => {
    it('offers the loop entry only where the host would start a loop', () => {
      const pane = { loopsEnabled: true, kind: 'claude', hasPills: true, parentSessionId: null, busy: false, hasLoop: false };
      expect(loopEntryAllowed(pane)).toBe(true);
      expect(loopEntryAllowed({ ...pane, loopsEnabled: false })).toBe(false);
      expect(loopEntryAllowed({ ...pane, kind: 'shell' })).toBe(false);
      expect(loopEntryAllowed({ ...pane, parentSessionId: 'parent' })).toBe(false);
      expect(loopEntryAllowed({ ...pane, busy: true })).toBe(false);
      expect(loopEntryAllowed({ ...pane, hasLoop: true })).toBe(false);
      expect(loopEntryAllowed({ ...pane, hasPills: false })).toBe(false);
    });

    it("refuses limits outside the host's ranges and empty ones", () => {
      const draft = makeLoop({ state: 'draft' });
      const base = formFromDraft(draft, 'Goal');
      const args = (over: Partial<typeof base>) => buildLoopStartArgs('p1', { ...base, ...over });
      expect(args({}).ok).toBe(true);
      for (const over of [
        { maxIterations: '' }, { maxIterations: '0' }, { maxIterations: '51' }, { maxIterations: '5000000000' }, { maxIterations: '2.5' },
        { maxMinutes: '' }, { maxMinutes: '1441' }, { maxCostUsd: '' }, { maxCostUsd: '0.05' }, { maxCostUsd: '501' }, { maxCostUsd: 'abc' },
      ]) {
        expect(args(over), JSON.stringify(over)).toEqual({ ok: false, errorKey: 'loop.ui.create.limitsInvalid' });
      }
      expect(args({ maxIterations: '50', maxMinutes: '1440', maxCostUsd: '500' }).ok).toBe(true);
      expect(args({ maxIterations: '1', maxMinutes: '1', maxCostUsd: '0.1' }).ok).toBe(true);
    });

    it('keeps the switch when a push leaves enabled out', () => {
      const store = new Store();
      store.dispatch({ kind: 'loops', enabled: true, loops: [] });
      store.dispatch({ kind: 'loops', loops: [makeLoop()] } as unknown as Parameters<Store['dispatch']>[0]);
      expect(store.getState().loops.enabled).toBe(true);
      expect(store.getState().loops.loops).toHaveLength(1);
    });

    it('applies a delta push: changed records replace, the rest stay, the host order wins (MC-239)', () => {
      const store = new Store();
      const [a, b] = [makeLoop({ id: 'a' }), makeLoop({ id: 'b' })];
      store.dispatch({ kind: 'loops', enabled: true, loops: [a, b] });
      store.dispatch({ kind: 'loops', rev: 1, enabled: true, loops: [a, b] });
      store.dispatch({ kind: 'loops', delta: true, rev: 2, order: ['a', 'b'], loops: [{ ...a, goal: 'changed' }] });
      expect(store.getState().loops.loops.map((l) => [l.id, l.goal])).toEqual([['a', 'changed'], ['b', b.goal]]);
      const c = makeLoop({ id: 'c' });
      store.dispatch({ kind: 'loops', delta: true, rev: 3, order: ['c', 'a'], loops: [c] });
      expect(store.getState().loops.loops.map((l) => l.id)).toEqual(['c', 'a']);
      expect(store.getState().loops.enabled).toBe(true);
    });

    it('orders pushes by revision: a stale delta or whole list is dropped, a gap asks for the whole list (MC-239)', () => {
      const store = new Store();
      const a = makeLoop({ id: 'a' });
      // A delta before any baseline cannot apply: the page asks for the whole list.
      store.dispatch({ kind: 'loops', delta: true, rev: 5, order: ['a'], loops: [a] });
      expect(store.getState().loops.needsResync).toBe(true);
      expect(store.getState().loops.loops).toHaveLength(0);
      // The whole list read at rev 4 arrives after that delta (rev 5) was dropped: taken, but it is older than the dropped
      // delta, so the page still asks for the list.
      store.dispatch({ kind: 'loops', enabled: true, rev: 4, loops: [a] });
      expect(store.getState().loops.needsResync).toBe(true);
      store.dispatch({ kind: 'loops', delta: true, rev: 5, order: ['a'], loops: [{ ...a, goal: 'new' }] });
      expect(store.getState().loops.loops[0]?.goal).toBe('new');
      expect(store.getState().loops.needsResync).toBeUndefined();
      // An older whole list (it crossed the push) never overwrites it, and an old delta is ignored.
      store.dispatch({ kind: 'loops', enabled: true, rev: 4, loops: [a] });
      expect(store.getState().loops.loops[0]?.goal).toBe('new');
      store.dispatch({ kind: 'loops', delta: true, rev: 5, order: ['a'], loops: [a] });
      expect(store.getState().loops.loops[0]?.goal).toBe('new');
      // A gap (rev 7 after 5) is not applied and asks again.
      store.dispatch({ kind: 'loops', delta: true, rev: 7, order: ['a'], loops: [a] });
      expect(store.getState().loops.needsResync).toBe(true);
      expect(store.getState().loops.loops[0]?.goal).toBe('new');
    });

    it('shows a requested pause as pausing until the loop really pauses', () => {
      expect(stateChip(makeLoop({ state: 'running', pausing: true }), t)).toEqual({ label: '멈추는 중', tone: 'wait' });
      expect(stateChip(makeLoop({ state: 'paused', pausing: false }), t).label).toBe('잠시 멈춤');
    });
  });
});
