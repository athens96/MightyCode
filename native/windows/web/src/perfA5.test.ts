// MC-303 Checklist #5: reproducible before/after measurements runnable without the desktop app.
// Measures:
//   1. Diagram DOM node count for 200+ blocks before vs after viewport culling
//   2. Main-thread time colouring a large code block: sync Shiki vs Web Worker dispatch + LRU cache hit
//   3. Mounted rows for 1000-item lists (LoopTab, ReportBox notices/reports, GitWorkbenchPanel files) before vs after windowing
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from './app/context';
import {
  CODE_THEME,
  highlightCache,
  plainLines,
  requestHighlight,
  setHighlightWorkerFactoryForTests,
  type HighlightWorkerLike,
  type HighlightWorkerResponse,
} from './conversation/codeHighlight';
import { prepareShiki, tokenizeLoadedSync } from './conversation/shikiCore';
import { GitFilesList } from './git/GitWorkbenchPanel';
import type { GitWorkbenchFile } from './git/gitWorkbenchModel';
import { translator } from './i18n/locale';
import { LoopTab } from './loops/LoopTab';
import type { LoopRecord } from './loops/types';
import { Diagram, type DiagramMemory } from './mighty/Diagram';
import { emptyMighty, type MightyBlockCopy, type MightyPane } from './mighty/types';
import { NoticeCard, ReportCard, ReportFeedList, type ReportFeedItem } from './shell/ReportBox';
import type { BotReport, Notice } from './shell/reportRules';
import type { MightyGraphRun, RunSession } from './store/models';
import { Store, emptyState } from './store/store';

function countHtmlElements(html: string): number {
  return html.match(/<[a-zA-Z][^>]*>/g)?.length ?? 0;
}

function makeServices(store = new Store(emptyState)): AppServices {
  return {
    bridge: { call: () => Promise.resolve(null) } as unknown as AppServices['bridge'],
    store,
    t: translator([{}]),
  };
}

function buildDiagram200Blocks(): { session: RunSession; mighty: MightyPane } {
  const at = '2026-12-10T00:00:00Z';
  // 50 runs × 4 blocks (request, work, 1 agent, result) = 200 blocks
  const runs: MightyGraphRun[] = [];
  const blocks: Record<string, MightyBlockCopy> = {};
  for (let i = 0; i < 50; i++) {
    const id = 'run-' + i;
    runs.push({
      id,
      input: 'Request ' + i,
      status: 'completed',
      finalOutput: 'Answer ' + i,
      rootEntries: [{ id: `u-${i}`, kind: 'user', text: 'Request ' + i, timestamp: at }],
      resultEntries: [{ id: `r-${i}`, kind: 'assistant', text: 'Answer ' + i, timestamp: at }],
      agents: [{ id: 'a', title: 'Worker ' + i, input: 'Do ' + i, status: 'completed', entries: [] }],
    });
    for (const suffix of ['request', 'work', 'agent:a', 'result']) {
      blocks[`${i + 1}:${id}:${suffix}`] = {
        kind: suffix.startsWith('agent:') ? 'agent' : suffix,
        title: `${suffix} ${i + 1}`,
        state: 'Done',
        status: 'completed',
        tone: 'done',
        help: '',
        indicator: 'none',
        outline: 'none',
        fromRecord: false,
      };
    }
  }
  const session: RunSession = {
    id: 'pane-bench',
    workspaceId: 'ws-1',
    title: 'Benchmark',
    kind: 'claude',
    provider: 'claude',
    model: 'sonnet',
    settings: { effort: 'medium', permissionMode: 'default', maxTurns: 0, maxBudgetUsd: 0 },
    status: 'running',
    createdAt: at,
    logs: [],
    draft: '',
    graphRuns: runs,
  };
  return { session, mighty: { ...emptyMighty, blocks } };
}

describe('MC-303 A-5 before/after performance measurements', () => {
  afterEach(() => {
    setHighlightWorkerFactoryForTests(null);
    highlightCache.clear();
  });

  it('1. Diagram with 200 blocks: DOM node count before vs after viewport culling', () => {
    const { session, mighty } = buildDiagram200Blocks();
    const services = makeServices();
    const memory: DiagramMemory = { opened: new Set(), setOpened: () => {}, measured: {}, setMeasured: () => {} };

    const beforeHtml = renderToStaticMarkup(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(Diagram, { session, mighty, memory, initialViewport: { w: 1280, h: 800 }, initialCamera: { x: 400, y: 0 }, cullOffscreen: false }),
      ),
    );
    const afterHtml = renderToStaticMarkup(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(Diagram, { session, mighty, memory, initialViewport: { w: 1280, h: 800 }, initialCamera: { x: 400, y: 0 }, cullOffscreen: true }),
      ),
    );

    const beforeNodes = countHtmlElements(beforeHtml);
    const afterNodes = countHtmlElements(afterHtml);
    const totalBlocks = Number(/data-node-count="(\d+)"/.exec(afterHtml)?.[1] ?? 0);
    const mountedBefore = Number(/data-mounted-count="(\d+)"/.exec(beforeHtml)?.[1] ?? 0);
    const mountedAfter = Number(/data-mounted-count="(\d+)"/.exec(afterHtml)?.[1] ?? 0);

    console.info(`[MC-303 bench] Diagram (${totalBlocks} blocks): mounted ${mountedBefore} -> ${mountedAfter}, DOM elements ${beforeNodes} -> ${afterNodes}`);
    expect(totalBlocks).toBeGreaterThanOrEqual(200);
    expect(mountedBefore).toBe(totalBlocks);
    expect(mountedAfter).toBeLessThan(20);
    expect(afterNodes).toBeLessThan(beforeNodes * 0.15);
  });

  it('2. Big code block highlighting (250-line TS, ~28 KB): sync main-thread Shiki vs worker-offload dispatch and cache hit', async () => {
    const lines = Array.from({ length: 250 }, (_, i) =>
      `export function metric_${i}(vals: readonly number[], k = ${i + 1}): number { return vals.reduce((a, b) => a + b * k, 0); }`,
    );
    const bigCode = lines.join('\n');
    expect(bigCode.length).toBeLessThan(40_000);

    // Warm up Shiki grammar so we measure pure tokenization cost (not one-time module import).
    await prepareShiki('typescript', CODE_THEME);

    const iterations = 5;
    const syncStart = performance.now();
    let syncTokensCount = 0;
    for (let i = 0; i < iterations; i++) {
      const tokenized = tokenizeLoadedSync(bigCode, 'typescript', CODE_THEME);
      syncTokensCount = tokenized?.length ?? 0;
    }
    const syncMs = (performance.now() - syncStart) / iterations;

    // Measure main-thread cost with Worker offload: plainLines + postMessage dispatch (tokenization runs off-thread).
    let workerCalls = 0;
    const listeners: ((event: MessageEvent<HighlightWorkerResponse>) => void)[] = [];
    const asyncWorker: HighlightWorkerLike = {
      postMessage(msg) {
        workerCalls += 1;
        setTimeout(() => {
          const response: HighlightWorkerResponse = { id: msg.id, lines: [[{ text: 'ok', color: '#fff' }]] };
          for (const l of listeners) l({ data: response } as MessageEvent<HighlightWorkerResponse>);
        }, 0);
      },
      addEventListener(type, listener) {
        if (type === 'message') listeners.push(listener as (event: MessageEvent<HighlightWorkerResponse>) => void);
      },
      terminate() {},
    };
    setHighlightWorkerFactoryForTests(() => asyncWorker);

    const workerStart = performance.now();
    const immediatePlain = plainLines(bigCode);
    const pending = requestHighlight(bigCode, 'typescript', CODE_THEME, 'pane-bench');
    const workerMainThreadMs = performance.now() - workerStart;
    const workerResult = await pending;

    const cacheStart = performance.now();
    const cachedResult = await requestHighlight(bigCode, 'typescript', CODE_THEME, 'pane-bench');
    const cacheHitMs = performance.now() - cacheStart;

    console.info(
      `[MC-303 bench] Highlight 250-line TS (${bigCode.length} chars): sync main-thread ${syncMs.toFixed(2)} ms -> worker main-thread dispatch ${workerMainThreadMs.toFixed(2)} ms, cache hit ${cacheHitMs.toFixed(3)} ms`,
    );
    expect(syncTokensCount).toBe(250);
    expect(immediatePlain).toHaveLength(250);
    expect(workerCalls).toBe(1);
    expect(workerResult).not.toBeNull();
    expect(cachedResult).toEqual(workerResult);
    expect(highlightCache.size).toBe(1);
    expect(workerMainThreadMs).toBeLessThan(syncMs);
  });

  it('3. 1000-item long lists: mounted rows before vs after windowing (LoopTab, ReportBox notices/reports, GitWorkbenchPanel)', () => {
    // 3a. LoopTab with 1000 completed loops
    const loops: LoopRecord[] = Array.from({ length: 1000 }, (_, i) => ({
      id: 'loop-' + i,
      workspaceId: 'ws-1',
      paneId: 'pane-' + i,
      title: 'Loop task ' + i,
      goal: 'Goal ' + i,
      agent: 'claude',
      state: 'passed',
      phase: 'done',
      limits: { maxIterations: 5, maxMinutes: 60, maxCostUsd: 10 },
      iterations: [],
      guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
      costUsd: 0.42,
      startedAt: '2026-12-10T00:00:00Z',
      finishedAt: '2026-12-10T00:05:00Z',
      completedAt: '2026-12-10T00:06:00Z',
      criteria: [],
    }));
    const loopStore = new Store({ ...emptyState, loops: { enabled: true, loops } });
    const loopServices = makeServices(loopStore);
    const loopsBefore = (renderToStaticMarkup(createElement(ServicesContext.Provider, { value: loopServices }, createElement(LoopTab, { search: '', selectedLoopId: null, virtualize: false }))).match(/data-testid="sidebar-loop-row"/g) ?? []).length;
    const loopsAfter = (renderToStaticMarkup(createElement(ServicesContext.Provider, { value: loopServices }, createElement(LoopTab, { search: '', selectedLoopId: null, virtualize: true }))).match(/data-testid="sidebar-loop-row"/g) ?? []).length;

    // 3b. ReportBox Notice box (general notices) with 1000 notices
    const noticeServices = makeServices();
    const noticeItems: ReportFeedItem[] = Array.from({ length: 1000 }, (_, i) => ({
      kind: 'notice',
      key: 'notice:' + i,
      notice: {
        id: 'n-' + i,
        status: 'ok',
        title: 'Task ' + i,
        workspace: 'repo',
        at: '2026-12-10T00:00:00Z',
        summary: 'Finished work ' + i,
        pane: 'pane-1',
        run: 'run-1',
        read: true,
      } as Notice,
    }));
    const renderNoticeItem = (item: ReportFeedItem) =>
      item.kind === 'notice'
        ? createElement(NoticeCard, { notice: item.notice, onRead: () => {}, onGo: () => {}, onClear: () => {} })
        : null;
    const noticesBefore = (renderToStaticMarkup(createElement(ServicesContext.Provider, { value: noticeServices }, createElement(ReportFeedList, { items: noticeItems, renderItem: renderNoticeItem, virtualize: false }))).match(/data-testid="notice-card"/g) ?? []).length;
    const noticesAfter = (renderToStaticMarkup(createElement(ServicesContext.Provider, { value: noticeServices }, createElement(ReportFeedList, { items: noticeItems, renderItem: renderNoticeItem, virtualize: true }))).match(/data-testid="notice-card"/g) ?? []).length;

    // 3c. ReportBox Bot reports with 1000 reports
    const reportItems: ReportFeedItem[] = Array.from({ length: 1000 }, (_, i) => ({
      kind: 'report',
      key: 'report:' + i,
      report: {
        id: 'r-' + i,
        handle: 'ci',
        job: 'nightly',
        at: '2026-12-10T00:00:00Z',
        status: 'report',
        summary: 'Report ' + i,
        items: [],
        repeat: 1,
        read: true,
      } as BotReport,
    }));
    const renderReportItem = (item: ReportFeedItem) =>
      item.kind === 'report'
        ? createElement(ReportCard, {
            report: item.report, expanded: false, onToggle: () => {}, onOpenPane: () => {}, onGo: () => {},
            onRerun: () => {}, onThumb: () => {}, onOpenUrl: () => {},
          })
        : null;
    const reportsBefore = (renderToStaticMarkup(createElement(ServicesContext.Provider, { value: noticeServices }, createElement(ReportFeedList, { items: reportItems, renderItem: renderReportItem, virtualize: false }))).match(/data-testid="report-card"/g) ?? []).length;
    const reportsAfter = (renderToStaticMarkup(createElement(ServicesContext.Provider, { value: noticeServices }, createElement(ReportFeedList, { items: reportItems, renderItem: renderReportItem, virtualize: true }))).match(/data-testid="report-card"/g) ?? []).length;

    // 3d. GitWorkbenchPanel changed files list with 1000 files
    const gitFiles: GitWorkbenchFile[] = Array.from({ length: 1000 }, (_, i) => ({
      path: `src/module_${i}/file_${i}.ts`,
      indexStatus: ' ',
      worktreeStatus: 'M',
      mark: 'M',
      staged: false,
      unstaged: true,
      untracked: false,
      conflicted: false,
    }));
    const gitProps = {
      files: gitFiles,
      activeFilePath: gitFiles[0]!.path,
      selectedPaths: new Set<string>(),
      busy: false,
      loading: false,
      label: 'Git',
      emptyLabel: 'Clean',
      stagedBadge: 'Staged',
      stageFileLabel: 'Stage',
      unstageFileLabel: 'Unstage',
      onSelectFile: () => {},
      onToggleChecked: () => {},
      onStageFile: () => {},
      onUnstageFile: () => {},
    };
    const gitBefore = (renderToStaticMarkup(createElement(GitFilesList, { ...gitProps, virtualize: false })).match(/role="option"/g) ?? []).length;
    const gitAfter = (renderToStaticMarkup(createElement(GitFilesList, { ...gitProps, virtualize: true })).match(/role="option"/g) ?? []).length;

    console.info(
      `[MC-303 bench] 1000-item lists mounted rows: LoopTab ${loopsBefore} -> ${loopsAfter}, Notices ${noticesBefore} -> ${noticesAfter}, Reports ${reportsBefore} -> ${reportsAfter}, GitFiles ${gitBefore} -> ${gitAfter}`,
    );
    expect(loopsBefore).toBe(1000);
    expect(loopsAfter).toBeLessThan(30);
    expect(noticesBefore).toBe(1000);
    expect(noticesAfter).toBeLessThan(30);
    expect(reportsBefore).toBe(1000);
    expect(reportsAfter).toBeLessThan(30);
    expect(gitBefore).toBe(1000);
    expect(gitAfter).toBeLessThan(50);
  });
});
