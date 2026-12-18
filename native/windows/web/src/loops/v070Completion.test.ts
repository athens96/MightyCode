import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Bridge, type HostPort } from '../bridge/bridge';
import { translator } from '../i18n/locale';
import { Store } from '../store/store';
import ko from '@locales/ko.json';
import en from '@locales/en.json';
import loopDetailSource from './LoopDetail.tsx?raw';
import sidebarSource from '../shell/Sidebar.tsx?raw';
import shellSource from '../shell/Shell.tsx?raw';
import worktreeBarSource from '../pane/WorktreeBar.tsx?raw';
import reportBoxSource from '../shell/ReportBox.tsx?raw';
import { LoopBand } from './LoopBand';
import { LoopAgentNotesCard, LoopDetail, openLoopReference, openMainProjectTasks, openMainProjectWorkMap } from './LoopDetail';
import { closeLoopDetailEvent } from './events';
import { resolveEventPaneId } from '../shell/Shell';
import { LoopFinalReport, LoopFinishBar, finishStepStates } from './LoopFinish';
import { LoopProgressCard } from './LoopProgressCard';
import { LoopRoundCard } from './LoopRoundCard';
import { LoopTab } from './LoopTab';
import { loopReview, pauseGuideKey, pauseReasonWords, sanitizeDisplayText, unreadAgentNotesCount, whyProgressNow } from './model';
import { buildLoopReport, formatLoopReportMarkdown } from './report';
import type { LoopRound, LoopRoundsAnswer } from './rounds';
import type { LoopRecord } from './types';

const tEn = translator([en as Record<string, string>]);
const tKo = translator([ko as Record<string, string>]);

function makeLoop(over: Partial<LoopRecord> = {}): LoopRecord {
  return {
    id: 'loop-v070-1',
    paneId: 'p1',
    workspaceId: 'w1',
    title: 'v0.7.0 Loop Completion',
    goal: 'Deliver a clear, safe, fast v0.7.0 loop connected to release.',
    state: 'passed',
    phase: 'done',
    bot: 'loopbot',
    criteria: [
      {
        id: 'c1',
        text: 'Web unit tests',
        check: { kind: 'command', name: 'web', command: 'npm test', cwd: 'native/windows/web' },
        level: 'L2',
        status: 'passed',
        evidence: { level: 'L2', summary: '42 passed', durationMs: 800 },
      },
    ],
    limits: { maxIterations: 10, maxMinutes: 60, maxCostUsd: 5 },
    iterations: [
      {
        n: 1,
        kind: 'build',
        runId: 'run-1',
        startedAt: '2026-12-04T01:00:00Z',
        finishedAt: '2026-12-04T01:02:00Z',
        outcome: 'passed',
        failed: [],
        changedFiles: 3,
        added: 45,
        removed: 10,
        costUsd: 0.25,
      },
    ],
    improvements: [
      {
        round: 1,
        lens: 'security',
        runId: 'run-imp-1',
        startedAt: '2026-12-04T01:03:00Z',
        finishedAt: '2026-12-04T01:04:00Z',
        outcome: 'kept',
        changedFiles: 1,
        added: 12,
        removed: 2,
        costUsd: 0.08,
      },
    ],
    guard: { protectedFiles: 15, touched: [], testsAtStart: 100, testsNow: 108, skipsAdded: 0, flags: [] },
    requireNewTest: true,
    costUsd: 0.33,
    startedAt: '2026-12-04T01:00:00Z',
    finishedAt: '2026-12-04T01:04:00Z',
    stopReason: 'passed',
    baseCommit: '112233445566',
    ...over,
  };
}

function makeRound(runId: string, over: Partial<LoopRound> = {}): LoopRound {
  return {
    runId,
    asked: 'Implement feature',
    plan: [
      { text: 'Add peer agent note API', status: 'completed', files: 2 },
      { text: 'Wire release handoff controls', status: 'in_progress', files: 1 },
    ],
    said: [],
    uses: { edit: 3 },
    helpers: [],
    answer: 'Implemented v0.7.0 loop improvements and verified all checks.',
    base: 'b0',
    tree: 't1',
    files: [{ path: 'src/loops/LoopFinish.tsx', status: 'M', added: 20, removed: 4 }],
    more: 0,
    checks: [],
    live: false,
    ...over,
  };
}

function makeStoreWithWorkspace(paneOpen = true): Store {
  const store = new Store();
  store.dispatch({
    kind: 'snapshot',
    snapshot: {
      workspaces: [{ id: 'w1', name: 'MightyCode', path: '/repo' }],
      sessions: paneOpen
        ? [
            {
              id: 'p1',
              workspaceId: 'w1',
              title: '@loopbot',
              kind: 'agent',
              provider: 'claude',
              model: 'sonnet',
              status: 'idle',
              paneWorktree: {
                branch: 'mighty/p1',
                baseBranch: 'main',
                worktreePath: '/wt/p1',
                port: 4288,
              },
            },
          ]
        : [],
    } as never,
  });
  return store;
}

function render(node: ReturnType<typeof createElement>, t = tEn, store = new Store()): string {
  const services = { bridge: { call: () => Promise.resolve(null) }, store, t } as unknown as AppServices;
  return renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, node));
}

describe('v0.7.0 loop completion — usability, release handoff, security & performance', () => {
  it('explains HOW and WHY a running loop is working right now alongside the active plan step', () => {
    const running = makeLoop({
      state: 'running',
      phase: 'repair',
      finishedAt: null,
      stopReason: null,
      iterations: [
        {
          n: 1,
          kind: 'build',
          runId: 'run-1',
          startedAt: '2026-12-04T01:00:00Z',
          finishedAt: '2026-12-04T01:01:00Z',
          outcome: 'failed',
          failed: ['c1'],
          changedFiles: 1,
          added: 5,
          removed: 1,
          costUsd: 0.1,
        },
      ],
      progress: {
        step: 'repair',
        since: '2026-12-04T01:01:05Z',
      },
    });

    const why = whyProgressNow(running, tKo);
    expect(why).toContain('Web unit tests');

    const html = render(
      createElement(LoopProgressCard, {
        loop: running,
        liveRound: makeRound('live', { live: true }),
        whyNow: why,
        onOpenBot: () => {},
      }),
      tKo,
    );
    expect(html).toContain('data-testid="loop-progress-why"');
    expect(html).toContain('진행 이유');
    expect(html).toContain('data-testid="loop-progress-step"');
    expect(html).toContain('Wire release handoff controls');
    expect(html).toContain('1/2');
  });

  it('renders outcome summary strip and kept improvements inside the final report', () => {
    const loop = makeLoop({ mergedCommit: 'abcdef1234567890' });
    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': makeRound('run-1'),
        'run-imp-1': makeRound('run-imp-1', { answer: 'Hardened symlink stripping and judge secret redaction.' }),
      },
      live: null,
    };
    const html = render(createElement(LoopDetail, { loop, initialRounds: rounds }), tEn, makeStoreWithWorkspace(false));
    expect(html).toContain('data-testid="loop-final-outcome-strip"');
    expect(html).toContain('New test added (+8)');
    expect(html).toContain('1/1 improvements kept');
    expect(html).toContain('data-testid="loop-final-merged-sha"');
    expect(html).toContain('abcdef12');
    expect(html).toContain('data-testid="loop-report-lens-notes"');
    expect(html).toContain('Hardened symlink stripping and judge secret redaction.');
  });

  it('connects passed loops to pre-merge checks/PR and post-merge main project & release tools', () => {
    const openLoop = makeLoop({ state: 'passed', mergedCommit: null });
    const openHtml = render(
      createElement(LoopFinishBar, {
        loop: openLoop,
        report: buildLoopReport(openLoop, null, true),
        onViewPane: () => {},
        mergeAction: 'merge',
        baseBranch: 'main',
        onMerge: () => {},
        onCreatePr: () => {},
        onOpenChecks: () => {},
        onOpenGit: () => {},
        onOpenTasks: () => {},
        onOpenWorkMap: () => {},
        onCloseLoop: () => {},
      }),
      tEn,
    );
    expect(openHtml).toContain('data-testid="loop-open-checks"');
    expect(openHtml).toContain('data-testid="loop-create-pr"');
    expect(openHtml).toContain('Main project &amp; release');
    expect(openHtml.match(/loop-btn primary/g)).toHaveLength(1);

    const mergedLoop = makeLoop({ state: 'passed', mergedCommit: '7ca7005f61a4' });
    const mergedHtml = render(
      createElement(LoopFinishBar, {
        loop: mergedLoop,
        report: buildLoopReport(mergedLoop, null, false),
        onViewPane: () => {},
        baseBranch: 'main',
        onOpenGit: () => {},
        onOpenTasks: () => {},
        onOpenWorkMap: () => {},
        onCloseLoop: () => {},
      }),
      tEn,
    );
    expect(mergedHtml).toContain('data-testid="loop-finish-merged-next"');
    expect(mergedHtml).toContain('data-testid="loop-handoff-git"');
    expect(mergedHtml).toContain('data-testid="loop-handoff-tasks"');
    expect(mergedHtml).toContain('data-testid="loop-handoff-workmap"');
    expect(mergedHtml).toContain('data-testid="loop-close-loop"');
    expect(mergedHtml.match(/loop-btn primary/g)).toHaveLength(1);
  });

  it('hands off Tasks to the main workspace (preserving paneId: null) and closes LoopDetail before opening Work Map', () => {
    const dispatched: Array<{ type: string; detail?: unknown }> = [];
    const prevWindow = (globalThis as { window?: unknown }).window;
    (globalThis as { window?: unknown }).window = {
      dispatchEvent(event: Event) {
        dispatched.push({ type: event.type, detail: (event as CustomEvent).detail });
        return true;
      },
    };
    try {
      // 1. "릴리즈 작업 실행" dispatches paneId: null and Shell preserves null even when the loop bot pane is active.
      openMainProjectTasks('w1');
      const taskEvent = dispatched.find((e) => e.type === 'mighty:open-tasks');
      expect(taskEvent?.detail).toEqual({ workspaceId: 'w1', paneId: null });
      const detail = taskEvent?.detail as { workspaceId?: string | null; paneId?: string | null };
      expect(resolveEventPaneId(detail.paneId, 'pane-loop-bot')).toBeNull();
      expect(resolveEventPaneId(undefined, 'pane-loop-bot')).toBe('pane-loop-bot');
      expect(resolveEventPaneId('pane-explicit', 'pane-loop-bot')).toBe('pane-explicit');
      expect(shellSource).toContain('paneId={taskRunnerState.paneId}');
      expect(shellSource).not.toContain('paneId={taskRunnerState.paneId ?? activePaneId}');

      // 2. "워크맵 보기" closes LoopDetail BEFORE selecting the workspace and opening Work Map via a real Bridge instance
      //    (proving `Bridge.prototype.call` keeps its `this` binding and increments `nextId` instead of throwing TypeError).
      const order: string[] = [];
      (globalThis as { window?: unknown }).window = {
        dispatchEvent(event: Event) {
          order.push(`event:${event.type}`);
          return true;
        },
      };
      const posted: Array<{ kind: string; id: number; method: string; args?: unknown }> = [];
      let listener: ((event: { data: unknown }) => void) | null = null;
      const port: HostPort = {
        postMessage(message) {
          const msg = message as { kind: string; id: number; method: string; args?: unknown };
          order.push(`port:${msg.method}`);
          posted.push(msg);
          listener?.({ data: { kind: 'result', id: msg.id, ok: true, value: null } });
        },
        addEventListener(_type, fn) {
          listener = fn;
        },
      };
      const realBridge = new Bridge(port);
      openMainProjectWorkMap('w1', realBridge);
      expect(order).toEqual([`event:${closeLoopDetailEvent}`, 'port:selectWorkspace', 'port:openWorkMap']);
      expect(posted).toEqual([
        { kind: 'call', id: 1, method: 'selectWorkspace', args: { id: 'w1' } },
        { kind: 'call', id: 2, method: 'openWorkMap', args: { workspaceId: 'w1' } },
      ]);
      expect(loopDetailSource).toContain('openMainProjectWorkMap(loop.workspaceId, bridge)');
      expect(loopDetailSource).not.toContain('openMainProjectWorkMap(loop.workspaceId, bridge.call)');
    } finally {
      if (prevWindow === undefined) {
        delete (globalThis as { window?: unknown }).window;
      } else {
        (globalThis as { window?: unknown }).window = prevWindow;
      }
    }
  });

  it('shows peer agent status messages and guided pause callouts without duplicating discard/forget buttons', () => {
    const paused = makeLoop({
      state: 'paused',
      pauseReason: 'usageLimit',
      finishedAt: null,
      stopReason: null,
      agentNotes: [
        { id: 'n1', at: '2026-12-04T01:02:00Z', from: '@backend', text: 'Schema v2 deployed', delivered: true },
        { id: 'n2', at: '2026-12-04T01:03:00Z', from: '@qa', text: 'Re-check mobile edge case', delivered: false },
      ],
    });
    // MC-245: the guide names the fallback switch only when the screen draws one (the 실험실 handoff is off here).
    expect(pauseGuideKey(paused)).toBe('loop.ui.pause.guide.usageLimitWait');
    expect(pauseGuideKey(paused, true)).toBe('loop.ui.pause.guide.usageLimit');
    expect(pauseGuideKey({ pauseReason: 'checkTimedOut' }, true)).toBe('loop.ui.pause.guide.checkTimedOut');
    expect(pauseGuideKey({ pauseReason: null })).toBe('loop.ui.pause.guide.manual');
    // MC-489: a loop paused for the pane's account-switch card says why and what to do.
    expect(pauseGuideKey({ pauseReason: 'accountSwitch' }, true)).toBe('loop.ui.pause.guide.accountSwitch');
    expect(pauseReasonWords({ state: 'paused', pauseReason: 'accountSwitch' }, tEn)).toBe(tEn('loop.ui.pause.accountSwitch'));

    const pausedHtml = render(createElement(LoopDetail, { loop: paused }), tEn, makeStoreWithWorkspace(true));
    expect(pausedHtml).not.toContain('data-testid="loop-detail-fallback-toggle"');
    expect(pausedHtml).toContain(tEn('loop.ui.pause.guide.usageLimitWait'));
    expect(pausedHtml).not.toContain(tEn('loop.ui.pause.guide.usageLimit'));
    // MC-245: the note box stops at what the host keeps of a note.
    expect(pausedHtml).toContain('maxLength="500"');
    expect(pausedHtml).toContain('data-testid="loop-pause-guide"');
    expect(pausedHtml).toContain('data-testid="loop-agent-notes"');
    expect(pausedHtml).toContain('@backend');
    expect(pausedHtml).toContain('Delivered');
    expect(pausedHtml).toContain('Queued for next turn');
    expect(pausedHtml).toContain('data-testid="loop-note-input"');

    // Failed loop with open bot pane (unmerged work) shows Discard only, not duplicate Forget.
    const failedOpen = makeLoop({ state: 'failed', stopReason: 'sameFailure', bot: 'loopbot' });
    const failedOpenHtml = render(createElement(LoopDetail, { loop: failedOpen }), tEn, makeStoreWithWorkspace(true));
    expect(failedOpenHtml).toContain('data-testid="loop-discard"');
    expect(failedOpenHtml).not.toContain('data-testid="loop-forget"');
  });

  it('hardens Markdown export against CommonMark fence breakout and strips Bidi control chars', () => {
    expect(sanitizeDisplayText('safe\u202Eevil\u0007text')).toBe('safeeviltext');

    const loop = makeLoop({
      goal: 'Safe goal\n\u202E</details>\n<script>alert(1)</script>',
      mergedCommit: '99887766aabb',
      agentNotes: [
        { id: 'a1', at: '2026-12-04T01:01:00Z', from: '@peer', text: 'Status update', delivered: true },
      ],
    });
    const rounds: LoopRoundsAnswer = {
      rounds: {
        'run-1': makeRound('run-1', {
          answer: [
            '```ts `not-a-fence',
            '<script>alert(2)</script>',
            '   ```ts',
            'const inside = "<script>ok</script>";',
            '   ```',
            '~~~',
            'const tilde = "<script>ok</script>";',
            '~~~~',
            '<script>alert(3)</script>',
          ].join('\n'),
        }),
      },
      live: null,
    };

    const md = formatLoopReportMarkdown(loop, rounds, tEn, { now: Date.parse('2026-12-04T01:05:00Z') });
    expect(md).not.toContain('\u202E');
    expect(md).toContain('99887766');
    expect(md).toContain('Agent status messages');
    expect(md).toContain('@peer');
    // Unfenced HTML blocks in goal, fake backtick-info fence, and after tilde close are escaped as `\<script>`.
    expect(md).toContain('> \\<script>alert(1)</script>');
    expect(md).toContain('\\<script>alert(2)</script>');
    expect(md).toContain('\\<script>alert(3)</script>');
    // Real fenced code (3-space indented backtick & tilde) keeps inner code verbatim.
    expect(md).toContain('const inside = "<script>ok</script>";');
    expect(md).toContain('const tilde = "<script>ok</script>";');
    expect(worktreeBarSource).toContain('safeExternalHttpUrl');
    expect(reportBoxSource).toContain('safeExternalHttpUrl');
  });

  it('memoizes hot loop components and narrows Sidebar/Shell subscriptions', () => {
    const reactMemo = Symbol.for('react.memo');
    expect((LoopFinalReport as { $$typeof?: symbol }).$$typeof).toBe(reactMemo);
    expect((LoopRoundCard as { $$typeof?: symbol }).$$typeof).toBe(reactMemo);
    expect((LoopProgressCard as { $$typeof?: symbol }).$$typeof).toBe(reactMemo);

    expect(loopDetailSource).toContain('shallowEqual');
    expect(loopDetailSource).toContain('ReferenceContext.Provider');
    expect(loopDetailSource).toContain('now={turn.running ? now : 0}');
    expect(sidebarSource).toContain('useLoopLine(');
    expect(shellSource).not.toContain('loops: state.loops.loops');
  });

  it('treats passed bot loops with edits only in limitRuns as waiting for merge', () => {
    const limitEdited = makeLoop({
      state: 'passed',
      bot: 'loopbot',
      mergedCommit: null,
      iterations: [],
      improvements: [],
      limitRuns: [
        {
          kind: 'build',
          runId: 'r-limit-only',
          startedAt: '2026-12-04T01:00:00Z',
          finishedAt: '2026-12-04T01:01:00Z',
          changedFiles: 2,
          added: 12,
          removed: 1,
          costUsd: 0.12,
          inTurn: false,
        },
      ],
    });
    expect(loopReview(limitEdited, true)).toBe('open');
    expect(loopReview(limitEdited, false)).toBe('closed');
  });

  it('isolates peer note input state inside memoized LoopAgentNotesCard so keystrokes do not re-render LoopDetail', () => {
    const reactMemo = Symbol.for('react.memo');
    expect((LoopAgentNotesCard as { $$typeof?: symbol }).$$typeof).toBe(reactMemo);
    const html = render(
      createElement(LoopAgentNotesCard, {
        loopId: 'loop-1',
        notes: [{ id: 'n1', at: '2026-12-04T01:02:00Z', from: '@peer', text: 'Ready', delivered: false }],
        finished: false,
        disabled: false,
        onError: () => {},
      }),
      tEn,
    );
    expect(html).toContain('data-testid="loop-agent-notes"');
    expect(html).toContain('data-testid="loop-note-input"');
    expect(html).toContain('data-testid="loop-note-send"');
    expect(html).toContain('Ready');
    // LoopDetail body itself must not hold noteText state (which would re-render all cards on every keystroke).
    const detailStart = loopDetailSource.indexOf('export function LoopDetail(');
    expect(detailStart).toBeGreaterThan(0);
    const detailBody = loopDetailSource.slice(detailStart);
    expect(detailBody).not.toContain('setNoteText');
    expect(detailBody).toContain('EMPTY_AGENT_NOTES');
    expect(html).toContain('maxLength="500"');
  });

  it('highlights exactly one active step in LoopFinishBar and surfaces unread peer notes in LoopTab and LoopBand', () => {
    // 1. Stepper never highlights two steps as `now` at once and advances Release -> Finish after handoff.
    expect(finishStepStates(true, true, false)).toEqual({ merge: 'now', release: 'later', close: 'later' });
    expect(finishStepStates(false, true, false)).toEqual({ merge: 'done', release: 'now', close: 'later' });
    expect(finishStepStates(false, true, true)).toEqual({ merge: 'done', release: 'done', close: 'now' });
    expect(finishStepStates(false, false, false)).toEqual({ merge: 'done', release: null, close: 'now' });

    const mergedLoop = makeLoop({ state: 'passed', mergedCommit: '7ca7005f61a4' });
    const mergedHtml = render(
      createElement(LoopFinishBar, {
        loop: mergedLoop,
        report: buildLoopReport(mergedLoop, null, false),
        onViewPane: () => {},
        baseBranch: 'main',
        onOpenGit: () => {},
        onOpenTasks: () => {},
        onOpenWorkMap: () => {},
        onCloseLoop: () => {},
      }),
      tEn,
    );
    expect(mergedHtml.match(/class="now"/g)).toHaveLength(1);
    expect(mergedHtml.match(/aria-current="step"/g)).toHaveLength(1);

    // 2. Unread peer agent notes surface at a glance in both Sidebar LoopTab and Pane LoopBand.
    const activeWithNotes = makeLoop({
      state: 'running',
      finishedAt: null,
      stopReason: null,
      agentNotes: [
        { id: 'n1', at: '2026-12-04T01:02:00Z', from: '@backend', text: 'Done', delivered: true },
        { id: 'n2', at: '2026-12-04T01:03:00Z', from: '@qa', text: 'Check mobile layout', delivered: false },
      ],
    });
    expect(unreadAgentNotesCount(activeWithNotes)).toBe(1);
    expect(unreadAgentNotesCount({ ...activeWithNotes, state: 'passed' })).toBe(0);

    const store = makeStoreWithWorkspace(true);
    store.dispatch({ kind: 'loops', enabled: true, loops: [activeWithNotes] });
    const tabHtml = render(createElement(LoopTab, { search: '', selectedLoopId: null }), tEn, store);
    expect(tabHtml).toContain('data-testid="sidebar-loop-unread-notes"');
    expect(tabHtml).toContain('@qa: Check mobile layout');

    const bandHtml = render(createElement(LoopBand, { paneId: 'p1' }), tEn, store);
    expect(bandHtml).toContain('data-testid="pane-loop-band-notes"');
    expect(bandHtml).toContain('@qa: Check mobile layout');
  });

  it('preserves non-main merged target branch and opens report file links in main workspace after bot pane cleanup', () => {
    // 1. After merge cleanup removes the bot pane (`sessions: []`), LoopDetail shows the real merged target branch (`develop` / `master`), never fabricating `main`.
    const store = makeStoreWithWorkspace(false);
    const developMerged = makeLoop({
      state: 'passed',
      mergedCommit: '7ca7005f61a4',
      mergedBaseBranch: 'develop',
    });
    const developHtml = render(createElement(LoopDetail, { loop: developMerged }), tKo, store);
    expect(developHtml).toContain('develop 브랜치에 반영되었습니다');
    expect(developHtml).not.toContain('main 브랜치에 반영되었습니다');
    expect(developHtml).toContain('병합됨 · develop · 7ca7005f');

    const masterMerged = makeLoop({
      state: 'passed',
      mergedCommit: '88aa99bbccdd',
      mergedBaseBranch: 'master',
    });
    const masterHtml = render(createElement(LoopDetail, { loop: masterMerged }), tKo, store);
    expect(masterHtml).toContain('master 브랜치에 반영되었습니다');
    expect(masterHtml).not.toContain('main 브랜치에 반영되었습니다');

    const md = formatLoopReportMarkdown(developMerged, null, tKo, { paneOpen: false });
    expect(md).toContain('`7ca7005f` (`develop`)');

    // 2. Legacy merged loop without `mergedBaseBranch` and without an open bot pane shows a generic merged message instead of lying about `main`.
    const legacyMerged = makeLoop({
      state: 'passed',
      mergedCommit: '112233445566',
      mergedBaseBranch: null,
    });
    const legacyHtml = render(createElement(LoopDetail, { loop: legacyMerged }), tKo, store);
    expect(legacyHtml).toContain('병합이 반영되었습니다');
    expect(legacyHtml).not.toContain('main 브랜치에 반영되었습니다');

    // 3. Clicking a final report file link includes `workspaceId` via a real Bridge instance so host falls back to the main project folder when the bot pane is gone.
    const posted: Array<{ kind: string; id: number; method: string; args?: unknown }> = [];
    let listener: ((event: { data: unknown }) => void) | null = null;
    const port: HostPort = {
      postMessage(message) {
        const msg = message as { kind: string; id: number; method: string; args?: unknown };
        posted.push(msg);
        listener?.({ data: { kind: 'result', id: msg.id, ok: true, value: true } });
      },
      addEventListener(_type, fn) {
        listener = fn;
      },
    };
    const realBridge = new Bridge(port);
    openLoopReference(developMerged, { path: 'src/release.ts', line: 42 }, realBridge, false);
    expect(posted).toEqual([
      {
        kind: 'call',
        id: 1,
        method: 'openInEditor',
        args: { source: 'reference', paneId: 'p1', workspaceId: 'w1', path: 'src/release.ts', line: 42 },
      },
    ]);

    // Remote workspaces still suppress local editor opening.
    openLoopReference(developMerged, { path: 'src/release.ts', line: 42 }, realBridge, true);
    expect(posted).toHaveLength(1);
  });
});
