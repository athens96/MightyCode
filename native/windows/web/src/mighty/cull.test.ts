import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { emptyState, Store } from '../store/store';
import type { MightyGraphRun, RunSession } from '../store/models';
import { cullNodes, visibleBounds, visibleNodeIds } from './cull';
import { Diagram, type DiagramMemory } from './Diagram';
import { MarchingEdge } from './Marching';
import { emptyMighty, type MightyBlockCopy, type MightyPane } from './types';

function makeServices(): AppServices {
  const store = new Store(emptyState);
  return {
    bridge: { call: () => Promise.resolve(null) } as unknown as AppServices['bridge'],
    store,
    t: translator([{}]),
  };
}

function makeDiagramFixture(runCount: number): { session: RunSession; mighty: MightyPane } {
  const at = '2026-12-10T00:00:00Z';
  const runs: MightyGraphRun[] = [];
  const blocks: Record<string, MightyBlockCopy> = {};
  for (let i = 0; i < runCount; i++) {
    const id = 'run-' + i;
    runs.push({
      id,
      input: 'Request ' + i,
      status: i === runCount - 1 ? 'running' : 'completed',
      finalOutput: 'Answer ' + i,
      rootEntries: [{ id: `u-${i}`, kind: 'user', text: 'Request ' + i, timestamp: at }],
      resultEntries: [{ id: `r-${i}`, kind: 'assistant', text: 'Answer ' + i, timestamp: at }],
      agents: [
        { id: 'a', title: 'Worker A', input: 'Do A', status: 'completed', entries: [] },
        { id: 'b', title: 'Worker B', input: 'Do B', status: i === runCount - 1 ? 'running' : 'completed', entries: [] },
      ],
    });
    blocks[`${i + 1}:${id}:request`] = {
      kind: 'request', title: `Request ${i + 1}`, state: 'Done', status: 'completed', tone: 'done',
      help: '', indicator: 'none', outline: 'none', fromRecord: false,
    };
    blocks[`${i + 1}:${id}:agent:b`] = {
      kind: 'agent', title: 'Worker B', state: i === runCount - 1 ? 'Running' : 'Done',
      status: i === runCount - 1 ? 'running' : 'completed', tone: i === runCount - 1 ? 'run' : 'done',
      help: '', indicator: i === runCount - 1 ? 'animating' : 'none',
      outline: i === runCount - 1 ? 'marching' : 'none', fromRecord: false,
    };
  }
  const session: RunSession = {
    id: 'pane-1',
    workspaceId: 'ws-1',
    title: 'Diagram Perf',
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

describe('diagram viewport culling & compositor marching edge (MC-303)', () => {
  it('computes world-space visible bounds and culls off-screen nodes while keeping pinned IDs', () => {
    const bounds = visibleBounds({ x: -100, y: -500 }, { w: 1000, h: 600 }, 1, 200);
    expect(bounds).toEqual({ x: -100, y: 300, w: 1400, h: 1000 });

    const nodes = [
      { id: 'above', frame: { x: 0, y: 0, w: 300, h: 100 } },
      { id: 'inside', frame: { x: 0, y: 500, w: 300, h: 200 } },
      { id: 'below', frame: { x: 0, y: 2000, w: 300, h: 200 } },
    ];
    expect(visibleNodeIds(nodes, { x: -100, y: -500 }, { w: 1000, h: 600 }, 1, 200)).toEqual(['inside']);
    expect(cullNodes(nodes, { x: -100, y: -500 }, { w: 1000, h: 600 }, 1, 200, new Set(['below'])).map((n) => n.id)).toEqual(['inside', 'below']);
  });

  it('unmounts MarchingEdge when off-screen (active=false) and marks data-paused when app is hidden', () => {
    const activeHtml = renderToStaticMarkup(createElement(MarchingEdge, { w: 300, h: 180, active: true, paused: false }));
    expect(activeHtml).toContain('class="mighty-march"');
    expect(activeHtml).not.toContain('data-paused="1"');

    const offscreenHtml = renderToStaticMarkup(createElement(MarchingEdge, { w: 300, h: 180, active: false, paused: false }));
    expect(offscreenHtml).toBe('');

    const pausedHtml = renderToStaticMarkup(createElement(MarchingEdge, { w: 300, h: 180, active: true, paused: true }));
    expect(pausedHtml).toContain('data-paused="1"');
  });

  it('draws dot grid and edges as consolidated SVG layers and culls off-screen blocks', () => {
    const { session, mighty } = makeDiagramFixture(40);
    const services = makeServices();
    const memory: DiagramMemory = { opened: new Set(), setOpened: () => {}, measured: {}, setMeasured: () => {} };

    const html = renderToStaticMarkup(
      createElement(
        ServicesContext.Provider,
        { value: services },
        createElement(Diagram, { session, mighty, memory, initialViewport: { w: 1200, h: 800 }, initialCamera: { x: 400, y: 0 } }),
      ),
    );
    // One consolidated edges SVG with two path elements (quiet + live), and one dots SVG layer.
    expect(html.match(/data-testid="mighty-edges"/g)?.length).toBe(1);
    expect(html.match(/class="mighty-dots-layer"/g)?.length).toBe(1);
    const totalMatch = /data-node-count="(\d+)"/.exec(html);
    const mountedMatch = /data-mounted-count="(\d+)"/.exec(html);
    expect(Number(totalMatch?.[1])).toBeGreaterThanOrEqual(160);
    expect(Number(mountedMatch?.[1])).toBeLessThan(20);
  });
});
