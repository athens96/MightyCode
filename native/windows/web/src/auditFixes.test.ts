import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import en from '@locales/en.json';
import { ServicesContext, type AppServices } from './app/context';
import { translator } from './i18n/locale';
import { ApprovalCard } from './shell/ReportBox';
import { pickLoopAgent } from './loops/LoopCreateSheet';
import { createVoiceController, type VoicePhase, type VoiceStartResult } from './composer/voiceModel';
import { shareRun } from './mighty/share';
import { entries as terminalEntries, pruneClosedTerminals, type TerminalEntry } from './panes/terminal/entries';
import type { MightyGraphRun } from './store/models';
import botHomeSource from './shell/BotHome.tsx?raw';
import reportBoxSource from './shell/ReportBox.tsx?raw';
import shellSource from './shell/Shell.tsx?raw';
import gitWorkbenchSource from './git/GitWorkbenchPanel.tsx?raw';
import timelineSource from './mighty/Timeline.tsx?raw';
import cardsSource from './cards/Cards.tsx?raw';

const t = translator([en]);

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

  it('keeps BotHome marked as a page overlay, guards approval removal on ok===true, preserves explicit null paneId in Shell, blocks staging truncated hunks, and keeps Timeline setOpen pure', () => {
    expect(botHomeSource).toContain('data-page-overlay=""');
    expect(reportBoxSource).toContain('if (answer.ok === true)');
    expect(shellSource).toContain("detail?.paneId !== undefined ? detail.paneId : activePaneId");
    expect(gitWorkbenchSource).toContain('!activeFile.conflicted && hunk.rawPatch.length > 0');
    expect(timelineSource).not.toMatch(/setOpen\(\(s\)\s*=>\s*\{[^}]*onOpenRow/);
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

  it('Timeline uses shownRuns for agentIndex parity and renders main rows when row.input is present', () => {
    expect(timelineSource).toContain('shownRuns([...older, ...(session.graphRuns ?? [])])');
    expect(timelineSource).toContain('{open && (entries || row.input) && <RowBody entries={entries ?? []}');
  });

  it('Cards guards TerminalPrompt against double submit, clears stale error when cards empty, and cancels stale initial fetch', () => {
    expect(cardsSource).toContain('if (cards.length === 0) setError(null)');
    expect(cardsSource).toContain('if (!cancelled && !pushed && value)');
    expect(cardsSource).toContain('if (sendingRef.current) return;');
  });
});
