// @vitest-environment jsdom
import { act, createElement, StrictMode, type ReactElement } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from './app/context';
import { translator } from './i18n/locale';
import { ApprovalCard } from './shell/ReportBox';
import { pickLoopAgent } from './loops/LoopCreateSheet';
import { createVoiceController, type VoicePhase, type VoiceStartResult } from './composer/voiceModel';
import { shareRun } from './mighty/share';
import { entries as terminalEntries, pruneClosedTerminals, type TerminalEntry } from './panes/terminal/entries';
import { GitDiffBody } from './git/GitWorkbenchPanel';
import type { GitWorkbenchFile } from './git/gitWorkbenchModel';
import { Timeline } from './mighty/Timeline';
import type { TimelineGroup, TimelineRow } from './mighty/types';
import { BotHomeHost, openBotHome } from './shell/BotHome';
import type { BotHomeModel } from './shell/botHomeRules';
import { overlayBoxes } from './shell/overlay';
import type { LogEntry, MightyGraphAgent, MightyGraphRun, RunSession } from './store/models';
import { Store } from './store/store';

const t = translator([en]);

let unmount = () => {};
/** Draws `node` in the page, with `call` answering the host. */
async function mount(node: ReactElement, call: (method: string) => unknown = () => null): Promise<HTMLElement> {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  const host = document.body.appendChild(document.createElement('div'));
  const root = createRoot(host);
  unmount = () => { act(() => root.unmount()); host.remove(); };
  const services = { bridge: { call: (method: string) => Promise.resolve(call(method)) }, store: new Store(), t } as unknown as AppServices;
  await act(async () => root.render(createElement(StrictMode, null, createElement(ServicesContext.Provider, { value: services }, node))));
  return host;
}
afterEach(() => {
  unmount();
  unmount = () => {};
  vi.unstubAllGlobals();
});

describe('web UI audit fixes', () => {
  it('ApprovalCard disables Run when automation is paused while keeping Skip enabled', () => {
    const approval = {
      id: 'app-1',
      key: 'ci-fix',
      inbox: 'inbox-1',
      name: 'ci-fix',
      workspace: 'app',
      what: 'run npm test',
      at: '2026-11-30T01:00:00Z',
      event: { id: 'ev-1', source: 'github', type: 'ci_failed', subject: 'PR#12', title: 'Build failed', time: '2026-11-30T01:00:00Z', detail: '', fields: {} },
    };
    const renderCard = (paused: boolean) =>
      renderToStaticMarkup(
        createElement(
          ServicesContext.Provider,
          { value: { t } as unknown as AppServices },
          createElement(ApprovalCard, { approval, busy: false, paused, onDecide: () => {} }),
        ),
      );

    const pausedHtml = renderCard(true);
    expect(pausedHtml).toMatch(/disabled=""[^>]*data-testid="approval-run"|data-testid="approval-run"[^>]*disabled=""/);
    expect(pausedHtml).not.toMatch(/disabled=""[^>]*data-testid="approval-skip"|data-testid="approval-skip"[^>]*disabled=""/);

    const activeHtml = renderCard(false);
    expect(activeHtml).not.toMatch(/disabled=""[^>]*data-testid="approval-run"/);
  });

  it('pickLoopAgent falls back to an available CLI when Claude is unavailable', () => {
    const agents = [
      { id: 'claude', label: 'Claude', available: false, models: [], permissions: [] },
      { id: 'codex', label: 'Codex', available: true, models: [], permissions: [] },
      { id: 'gemini', label: 'Gemini', available: true, models: [], permissions: [] },
    ];
    expect(pickLoopAgent(agents, null)).toBe('codex');
    expect(pickLoopAgent(agents, 'claude')).toBe('codex');
    expect(pickLoopAgent(agents, 'gemini')).toBe('gemini');
  });

  it('an open bot home is one of the overlays a native terminal steps aside for', async () => {
    const home: BotHomeModel = {
      pane: 'p', handle: 'kong', title: 'kong', agent: 'Claude Code', permission: 'Ask', wide: false, asleep: false, muted: false, paused: false,
      spent: 0, approvals: [], jobs: [], runs: [],
    };
    const host = await mount(createElement(BotHomeHost), (method) => (method === 'botHome' ? home : null));
    expect(overlayBoxes(document)).toHaveLength(0);
    await act(async () => openBotHome('p'));
    expect(host.querySelector('[data-testid="bot-home"]')).not.toBeNull();
    expect(overlayBoxes(document)).toHaveLength(1);
  });

  it('offers to stage a hunk only when its whole patch is here and the file has no conflict', () => {
    const file = (conflicted: boolean): GitWorkbenchFile => ({
      path: 'a.ts', mark: conflicted ? '!' : 'M', indexStatus: ' ', worktreeStatus: 'M', staged: false, unstaged: true, untracked: false, conflicted,
    });
    const offered = (rawPatch: string, conflicted = false) => renderToStaticMarkup(createElement(GitDiffBody, {
      diff: {
        path: 'a.ts', staged: false, binary: false, truncated: rawPatch === '',
        hunks: [{ index: 0, header: '@@ -1 +1 @@', oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, rawPatch, lines: [{ kind: 'add', text: 'x', newLine: 1 }] }],
      } as unknown as Parameters<typeof GitDiffBody>[0]['diff'],
      activeFile: file(conflicted), diffLoading: false, viewingStagedDiff: false, busy: false,
      emptyLabel: '', stageHunkLabel: 'Stage', unstageHunkLabel: 'Unstage', onStageOrUnstageHunk: () => {},
    })).includes('data-testid="git-hunk-action-0"');
    expect(offered('@@ -1 +1 @@\n+x\n')).toBe(true);
    expect(offered('')).toBe(false);
    expect(offered('@@ -1 +1 @@\n+x\n', true)).toBe(false);
  });

  it('starts no other engine after the host said a start ended while it started, and stops one left behind by two quick starts (MC-154)', async () => {
    const log: string[] = [];
    let answer: (value: VoiceStartResult) => void = () => {};
    const controller = createVoiceController({
      getDisabled: () => false, getLanguage: () => 'ko-KR', fetchHints: async () => [], fetchNativeAvailable: async () => true,
      startNative: () => new Promise((resolve) => { log.push('start'); answer = resolve; }),
      stopNative: async (cancel) => { log.push('stop ' + cancel); },
      startWeb: async () => { log.push('web'); return true; },
      stopWeb: () => {}, onPhaseChange: () => {}, onResetVisuals: () => {}, onClearErrors: () => {}, onPermissionDenied: () => { log.push('denied'); },
      onError: () => {}, onLevel: () => {}, onPartial: () => {}, onDictated: () => {},
    });
    const settle = async () => { for (let n = 0; n < 6; n += 1) await Promise.resolve(); };
    const denied = controller.startVoice();
    await settle();
    controller.handleNativeEvent({ state: 'permissionDenied' });
    answer({ started: false, reason: 'cancelled' });
    await denied;
    expect(log).toEqual(['start', 'denied']);
    expect(controller.getPhase()).toBe('idle');

    log.length = 0;
    const first = controller.startVoice();
    await settle();
    controller.stopVoice(true);
    const second = controller.startVoice();
    controller.stopVoice(true);
    answer({ started: true });
    await Promise.all([first, second]);
    expect(log).toEqual(['start', 'stop true']);
  });

  it('VoiceController stops native recording when PTT key/pointer is released while voiceStart is in-flight', async () => {
    let resolveStart!: (result: VoiceStartResult) => void;
    const startDeferred = new Promise<VoiceStartResult>((resolve) => {
      resolveStart = resolve;
    });
    const stopCalls: boolean[] = [];
    const phases: VoicePhase[] = [];
    const dictated: string[] = [];

    const controller = createVoiceController({
      getDisabled: () => false,
      getLanguage: () => 'ko-KR',
      fetchHints: async () => ['VoiceInput.tsx'],
      fetchNativeAvailable: async () => true,
      startNative: () => startDeferred,
      stopNative: async (cancel) => {
        stopCalls.push(cancel);
      },
      startWeb: async () => false,
      stopWeb: () => {},
      onPhaseChange: (p) => phases.push(p),
      onResetVisuals: () => {},
      onClearErrors: () => {},
      onPermissionDenied: () => {},
      onError: () => {},
      onLevel: () => {},
      onPartial: () => {},
      onDictated: (text) => dictated.push(text),
    });

    // Start PTT: fetchHints and fetchNativeAvailable settle quickly, entering recording UI while voiceStart is still pending.
    const startPromise = controller.startVoice();
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();

    expect(controller.getPhase()).toBe('recording');
    expect(controller.isStarting()).toBe(true);
    expect(stopCalls).toEqual([]);

    // User holds >= 260ms and releases while host's port.start() is still running.
    controller.releasePushToTalk(320);

    // Must NOT drop the release or fire a premature no-op voiceStop before voiceStart registers ACTIVE.
    expect(controller.getPhase()).toBe('transcribing');
    expect(stopCalls).toEqual([]);

    // Host finishes port.start(), pushes `recording`, and resolves voiceStart({ started: true }).
    controller.handleNativeEvent({ state: 'recording' });
    expect(controller.getPhase()).toBe('transcribing');

    resolveStart({ started: true });
    await startPromise;

    // Now voiceStop(cancel: false) must be sent AFTER voiceStart completed, and recording must NOT continue.
    expect(stopCalls).toEqual([false]);
    expect(controller.getPhase()).toBe('transcribing');

    // Host emits final transcript.
    controller.handleNativeEvent({ state: 'result', text: 'hello world' });
    expect(controller.getPhase()).toBe('idle');
    expect(dictated).toEqual(['hello world']);
  });

  it('VoiceController aborts cleanly without starting native recording when PTT is released during voiceHints/voiceStatus', async () => {
    let resolveStatus!: (available: boolean) => void;
    const statusDeferred = new Promise<boolean>((resolve) => {
      resolveStatus = resolve;
    });
    let startNativeCalls = 0;

    const controller = createVoiceController({
      getDisabled: () => false,
      getLanguage: () => 'en-US',
      fetchHints: async () => [],
      fetchNativeAvailable: () => statusDeferred,
      startNative: async () => {
        startNativeCalls += 1;
        return { started: true };
      },
      stopNative: async () => {},
      startWeb: async () => false,
      stopWeb: () => {},
      onPhaseChange: () => {},
      onResetVisuals: () => {},
      onClearErrors: () => {},
      onPermissionDenied: () => {},
      onError: () => {},
      onLevel: () => {},
      onPartial: () => {},
      onDictated: () => {},
    });

    const startPromise = controller.startVoice();
    await Promise.resolve();
    await Promise.resolve();

    expect(controller.isStarting()).toBe(true);
    controller.releasePushToTalk(400);

    resolveStatus(true);
    await startPromise;

    expect(startNativeCalls).toBe(0);
    expect(controller.getPhase()).toBe('idle');
    expect(controller.isStarting()).toBe(false);
  });

  it('VoiceController cancels an in-flight voiceStart on Escape and ignores late recording pushes', async () => {
    let resolveStart!: (result: VoiceStartResult) => void;
    const startDeferred = new Promise<VoiceStartResult>((resolve) => {
      resolveStart = resolve;
    });
    const stopCalls: boolean[] = [];

    const controller = createVoiceController({
      getDisabled: () => false,
      getLanguage: () => 'ko-KR',
      fetchHints: async () => [],
      fetchNativeAvailable: async () => true,
      startNative: () => startDeferred,
      stopNative: async (cancel) => {
        stopCalls.push(cancel);
      },
      startWeb: async () => false,
      stopWeb: () => {},
      onPhaseChange: () => {},
      onResetVisuals: () => {},
      onClearErrors: () => {},
      onPermissionDenied: () => {},
      onError: () => {},
      onLevel: () => {},
      onPartial: () => {},
      onDictated: () => {},
    });

    const startPromise = controller.startVoice();
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();

    controller.stopVoice(true);
    expect(controller.getPhase()).toBe('idle');

    // Late host push must not flip phase back to recording.
    controller.handleNativeEvent({ state: 'recording' });
    expect(controller.getPhase()).toBe('idle');

    resolveStart({ started: true });
    await startPromise;

    expect(stopCalls).toEqual([true]);
    expect(controller.getPhase()).toBe('idle');
  });

  it('shareRun propagates updates to steps, checkpoints, and agent background/figures/noticeReply', () => {
    const baseRun: MightyGraphRun = {
      id: 'run-1',
      input: 'ship it',
      status: 'running',
      rootEntries: [],
      resultEntries: [],
      agents: [{
        id: 'agent-1',
        title: 'Worker',
        input: 'work',
        status: 'running',
        entries: [],
        background: false,
      }],
      steps: [{ key: 's1', content: 'Step 1', status: 'in_progress' }],
      checkpoints: [],
    };

    const withStepDone: MightyGraphRun = {
      ...baseRun,
      steps: [{ key: 's1', content: 'Step 1', status: 'completed' }],
    };
    const sharedSteps = shareRun(baseRun, withStepDone);
    expect(sharedSteps).not.toBe(baseRun);
    expect(sharedSteps.steps?.[0]?.status).toBe('completed');

    const withCheckpoint: MightyGraphRun = {
      ...baseRun,
      checkpoints: [{ kind: 'turn', tree: 'abc', at: '2026-11-30T00:00:00Z', files: [] }],
    };
    const sharedCkpt = shareRun(baseRun, withCheckpoint);
    expect(sharedCkpt).not.toBe(baseRun);
    expect(sharedCkpt.checkpoints).toHaveLength(1);

    const withAgentBackground: MightyGraphRun = {
      ...baseRun,
      agents: [{
        ...baseRun.agents[0]!,
        background: true,
        noticeReply: 'done in bg',
        figures: { exitCode: 0 },
      }],
    };
    const sharedBg = shareRun(baseRun, withAgentBackground);
    expect(sharedBg).not.toBe(baseRun);
    expect(sharedBg.agents[0]?.background).toBe(true);
    expect(sharedBg.agents[0]?.noticeReply).toBe('done in bg');
    expect(sharedBg.agents[0]?.figures?.exitCode).toBe(0);
  });

  it('pruneClosedTerminals disposes background unmounted terminal entries removed from snapshot', () => {
    terminalEntries.clear();
    const disposed: string[] = [];
    const fakeEntry = (id: string) => ({
      dispose: () => {
        disposed.push(id);
        terminalEntries.delete(id);
      },
    }) as unknown as TerminalEntry;

    terminalEntries.set('pane-live', fakeEntry('pane-live'));
    terminalEntries.set('pane-closed', fakeEntry('pane-closed'));

    const count = pruneClosedTerminals(new Set(['pane-live']));
    expect(count).toBe(1);
    expect(disposed).toEqual(['pane-closed']);
    expect(terminalEntries.has('pane-live')).toBe(true);
    expect(terminalEntries.has('pane-closed')).toBe(false);
    terminalEntries.clear();
  });

  describe('the log view\'s rows', () => {
    const entry = (id: string, text: string): LogEntry => ({ id, kind: 'assistant', text, timestamp: '2026-11-30T00:00:00Z', provider: 'claude' });
    const agent = (id: string, text: string, background: boolean): MightyGraphAgent => ({
      id, title: id, input: '', status: 'completed', entries: [entry(id + '-e', text)], background,
    });
    const run: MightyGraphRun = {
      id: 'run-1', input: 'ship it', status: 'completed', rootEntries: [], resultEntries: [],
      // A background block is drawn in its notice run, so the host counts the rows' agents without it.
      agents: [agent('bg', 'said in the background', true), agent('worker', 'said by the worker', false)],
    };
    const row = (over: Partial<TimelineRow>): TimelineRow => ({ nodeId: 'n', kind: 'agent', kindLabel: '', title: 'row', tone: 'done', statusWord: '', ...over } as TimelineRow);
    const group: TimelineGroup = {
      runId: 'run-1', ordinal: 1, title: 'Request 1', status: 'completed', statusWord: 'Done', tone: 'done', input: 'ship it', tally: '', open: true, older: false, resultFolds: false,
      rows: [row({ nodeId: 'main', kind: 'main', input: 'ship it, all of it' }), row({ nodeId: 'worker', agentIndex: 0 })],
    };
    const draw = (onOpenRow: (id: string) => void) => mount(createElement(Timeline, {
      session: { id: 'p', provider: 'claude', graphRuns: [run] } as unknown as RunSession, groups: [group], older: [], onOpenRow,
    }));
    const open = (host: HTMLElement, id: string) => act(async () => host.querySelector<HTMLButtonElement>(`[data-node-id="${id}"] .timeline-card-head`)!.click());

    it('opens a request row on its words, and an agent row on that agent\'s own transcript', async () => {
      const host = await draw(() => {});
      await open(host, 'main');
      expect(host.querySelector('[data-node-id="main"] .timeline-body')?.textContent).toBe('ship it, all of it');
      await open(host, 'worker');
      expect(host.querySelector('[data-node-id="worker"] .timeline-body')?.textContent).toContain('said by the worker');
      expect(host.textContent).not.toContain('said in the background');
    });

    it('aims the diagram once at a row that opens, and not at one that folds', async () => {
      // Drawn under StrictMode, which runs a state updater twice: an aim sent from inside one would go out twice.
      const aimed: string[] = [];
      const host = await draw((id) => aimed.push(id));
      await open(host, 'worker');
      expect(aimed).toEqual(['worker']);
      await open(host, 'worker');
      expect(aimed).toEqual(['worker']);
    });
  });
});
