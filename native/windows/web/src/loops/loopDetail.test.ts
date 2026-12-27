// @vitest-environment jsdom
// The loop report as a person uses it (MC-544): what each control sends, and what it does not draw again. A part's renders are
// counted by the words it asks for: each part names a key no other part does.
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ServicesContext, type AppServices } from '../app/context';
import { Bridge } from '../bridge/bridge';
import type { AppSnapshot } from '../store/models';
import { Store } from '../store/store';
import { closeLoopDetailEvent } from './events';
import { LoopDetail } from './LoopDetail';
import type { LoopRound, LoopRoundsAnswer } from './rounds';
import type { LoopIteration, LoopRecord } from './types';

const host = document.createElement('div');
const call = vi.fn<(method: string, args?: Record<string, unknown>) => Promise<unknown>>();
const asked: string[] = [];
const t = (key: string, values?: Record<string, unknown>) => {
  asked.push(key);
  return values ? key + JSON.stringify(values) : key;
};
let root: ReturnType<typeof createRoot>;
let store: Store;

/** The words only this part of the report asks for. */
const part = {
  detail: 'loop.ui.report.timelineTitle',
  hero: 'loop.ui.final.title',
  heroRunning: 'loop.ui.report.goalLabel',
  finalReport: 'loop.ui.final.did',
  metrics: 'loop.ui.stat.elapsed',
  criteria: 'loop.ui.report.criteriaTitle',
  outcome: 'loop.ui.report.summaryTitle',
  notes: 'loop.ui.notes.title',
  progress: 'loop.ui.progress.title',
  openTurn: 'loop.ui.round.close',
  foldedTurn: 'loop.ui.round.open',
} as const;
const drawn = (name: keyof typeof part) => asked.filter((key) => key === part[name]).length;

const turn = (n: number, over: Partial<LoopIteration> = {}): LoopIteration => ({
  n, kind: n === 1 ? 'build' : 'repair', runId: `run-${n}`, startedAt: '2026-12-12T00:00:00Z', finishedAt: '2026-12-12T00:04:00Z',
  outcome: 'passed', failed: [], changedFiles: 1, added: 1, removed: 0, costUsd: 0, ...over,
});
const loop = (over: Partial<LoopRecord> = {}): LoopRecord => ({
  id: 'l1', paneId: 'p1', workspaceId: 'w1', title: 't', goal: 'g', state: 'passed', phase: 'done', bot: 'bot',
  criteria: [
    { id: 'c1', text: 'unit', check: { kind: 'command', command: 'npm test' }, level: 'L2', status: 'passed' },
    { id: 'c2', text: 'lint', check: { kind: 'command', command: 'npm run lint' }, level: 'L1', status: 'passed' },
  ],
  limits: { maxIterations: 10, maxMinutes: 120, maxCostUsd: 5 },
  iterations: [turn(1, { outcome: 'failed', failed: ['c1'] }), turn(2, { outcome: 'failed', failed: ['c2'] }), turn(3)],
  guard: { protectedFiles: 0, touched: [], testsAtStart: 0, testsNow: 0, skipsAdded: 0, flags: [] },
  costUsd: 0, startedAt: '2026-12-12T00:00:00Z', finishedAt: '2026-12-12T00:05:00Z', stopReason: 'passed', baseCommit: 'a1',
  ...over,
} as LoopRecord);
const running = (over: Partial<LoopRecord> = {}) => loop({
  state: 'running', phase: 'repair', finishedAt: null, stopReason: null, progress: { step: 'repair', since: '2026-12-12T00:04:00Z' },
  iterations: [turn(1, { outcome: 'failed', failed: ['c1'] }), turn(2, { outcome: 'running', finishedAt: undefined })],
  ...over,
} as Partial<LoopRecord>);
const round = (runId: string, answer: string): LoopRound => ({
  runId, asked: '', plan: [], said: [], uses: {}, helpers: [], answer, base: 'b', tree: 't', files: [], more: 0, checks: [], live: false,
});

const snapshot = (workspace: Record<string, unknown> = {}) => ({
  workspaces: [{ id: 'w1', name: 'repo', path: '/repo', ...workspace }],
  sessions: [{ id: 'p1', workspaceId: 'w1', status: 'idle', title: 'bot', logs: [] }],
}) as unknown as AppSnapshot;

const draw = (record: LoopRecord, rounds: LoopRoundsAnswer | null = null, bridge: unknown = { call }) =>
  act(async () => root.render(createElement(ServicesContext.Provider,
    { value: { bridge, store, t } as unknown as AppServices }, createElement(LoopDetail, { loop: record, initialRounds: rounds }))));
const find = <T extends HTMLElement = HTMLButtonElement>(id: string) => host.querySelector<T>(`[data-testid="${id}"]`)!;
const press = (target: string | HTMLElement) => act(async () => (typeof target === 'string' ? find(target) : target).click());
const sent = (method: string) => call.mock.calls.filter(([name]) => name === method).map(([, args]) => args);

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  document.body.append(host);
  call.mockReset().mockResolvedValue(null);
  store = new Store();
  store.dispatch({ kind: 'snapshot', snapshot: snapshot() });
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('typing a note draws only the note card again', async () => {
  await draw(running());
  const input = find<HTMLInputElement>('loop-note-input');
  const type = (text: string) => act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  // React may draw a component once more before it sees that a state set to the same value (the cleared error) changes nothing.
  await type('S');
  asked.length = 0;
  await type('Schema v2 is out');
  expect(input.value).toBe('Schema v2 is out');
  expect(drawn('notes')).toBeGreaterThan(0);
  expect(drawn('detail')).toBe(0);
});

it('opening a turn of a finished loop draws that turn, not the report over it', async () => {
  await draw(loop({ judgements: [{ at: '2026-12-12T00:04:30Z', verdict: 'met', reason: 'ok', agent: 'codex', costUsd: 0 }] }));
  for (const name of ['hero', 'metrics', 'criteria', 'outcome'] as const) expect(drawn(name), name).toBeGreaterThan(0);
  asked.length = 0;
  await press(host.querySelector<HTMLButtonElement>('[data-turn] [data-testid="loop-round-toggle"][aria-expanded="false"]')!);
  expect(drawn('detail')).toBeGreaterThan(0);
  expect({ opened: drawn('openTurn'), others: drawn('foldedTurn') }).toEqual({ opened: 1, others: 0 });
  expect({ hero: drawn('hero'), metrics: drawn('metrics'), criteria: drawn('criteria'), outcome: drawn('outcome') })
    .toEqual({ hero: 0, metrics: 0, criteria: 0, outcome: 0 });
});

it('opening a turn of a running loop does not draw its progress or its (empty) notes again', async () => {
  await draw(running());
  for (const name of ['heroRunning', 'progress', 'notes'] as const) expect(drawn(name), name).toBeGreaterThan(0);
  asked.length = 0;
  await press(host.querySelector<HTMLButtonElement>('[data-turn] [data-testid="loop-round-toggle"][aria-expanded="false"]')!);
  expect(drawn('detail')).toBeGreaterThan(0);
  expect({ hero: drawn('heroRunning'), progress: drawn('progress'), notes: drawn('notes') }).toEqual({ hero: 0, progress: 0, notes: 0 });
});

it('unfolding a long goal does not draw the final report under it again', async () => {
  await draw(loop({ goal: 'a long goal\n'.repeat(80) }));
  expect(drawn('finalReport')).toBeGreaterThan(0);
  asked.length = 0;
  await press('loop-goal-toggle');
  expect(drawn('hero')).toBeGreaterThan(0);
  expect(drawn('finalReport')).toBe(0);
});

it('the clock of a running loop moves its own turn, not the finished ones', async () => {
  vi.useFakeTimers();
  await draw(running());
  asked.length = 0;
  await act(async () => { vi.advanceTimersByTime(15_000); });
  expect({ running: drawn('openTurn'), finished: drawn('foldedTurn') }).toEqual({ running: 1, finished: 0 });
});

it('a push that changes nothing the report shows does not draw it again', async () => {
  await draw(loop());
  asked.length = 0;
  await act(async () => { store.dispatch({ kind: 'snapshot', snapshot: snapshot() }); });
  expect(drawn('detail')).toBe(0);
});

it('each opened turn tells its own reason', async () => {
  await draw(loop());
  await press('loop-toggle-all');
  const reasons = Object.fromEntries([...host.querySelectorAll<HTMLElement>('[data-turn]')]
    .map((card) => [card.querySelector('.loop-iteration-n')!.textContent, card.querySelector('.loop-round-why-row')!.textContent]));
  expect(reasons).toEqual({
    'loop.ui.iterationNumber{"n":1}': 'loop.ui.round.why.goal',
    'loop.ui.iterationNumber{"n":2}': expect.stringContaining('unit'),
    'loop.ui.iterationNumber{"n":3}': expect.stringContaining('lint'),
  });
});

it('opens a file named in the report in the editor, but not one of a connected computer', async () => {
  const rounds: LoopRoundsAnswer = { rounds: { 'run-3': round('run-3', 'See [the report](src/report.ts).') }, live: null };
  const link = () => host.querySelector<HTMLElement>('[data-testid="loop-report-conclusion"] [data-path]')!;
  await draw(loop(), rounds);
  await press(link());
  expect(sent('openInEditor')).toEqual([{ source: 'reference', paneId: 'p1', workspaceId: 'w1', path: 'src/report.ts' }]);
  call.mockClear();
  await act(async () => { store.dispatch({ kind: 'snapshot', snapshot: snapshot({ ssh: { host: 'studio' } }) }); });
  await press(link());
  expect(sent('openInEditor')).toEqual([]);
});

it.each([[true, 'auto'], [false, 'smooth']])('jumps to a turn with reduced motion %s as %s', async (reduce, behavior) => {
  vi.stubGlobal('matchMedia', (query: string) => ({ matches: reduce && query.includes('prefers-reduced-motion') }));
  const scroll = vi.fn();
  const before = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = scroll;
  try {
    await draw(loop());
    await press(host.querySelector<HTMLButtonElement>('.loop-strip-item')!);
    expect(scroll.mock.calls).toEqual([[{ block: 'start', behavior }]]);
  } finally {
    Element.prototype.scrollIntoView = before;
  }
});

it('copies the report once at a time', async () => {
  await draw(loop());
  let done = (_: unknown) => {};
  call.mockImplementation((method) => (method === 'auditCopy' ? new Promise((resolve) => { done = resolve; }) : Promise.resolve(null)));
  await press('loop-copy-report');
  expect(find('loop-copy-report').disabled).toBe(true);
  await act(async () => done({ copied: true, redacted: 0 }));
  expect(find('loop-copy-report').disabled).toBe(false);
  expect(find('loop-copy-report').textContent).toBe('loop.ui.report.copied');
});

it('never puts the unredacted report on the clipboard itself when the host does not copy it', async () => {
  const writeText = vi.fn(() => Promise.resolve());
  const execCommand = vi.fn(() => true);
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText, write: writeText } });
  Object.defineProperty(document, 'execCommand', { configurable: true, value: execCommand });
  try {
    await draw(loop());
    for (const answer of [() => Promise.reject(new Error('clipboard locked')), () => Promise.resolve(null)]) {
      call.mockImplementation((method) => (method === 'auditCopy' ? answer() : Promise.resolve(null)));
      await press('loop-copy-report');
    }
    expect(sent('auditCopy')).toHaveLength(2);
    expect(find('loop-detail-error').textContent).toContain('clipboard locked');
    expect(find('loop-copy-report').textContent).toBe('loop.ui.report.copy');
    expect(writeText).not.toHaveBeenCalled();
    expect(execCommand).not.toHaveBeenCalled();
  } finally {
    Reflect.deleteProperty(navigator, 'clipboard');
    Reflect.deleteProperty(document, 'execCommand');
  }
});

it('워크맵 보기 closes the report, then opens the main workspace\'s work map through the real bridge', async () => {
  const order: string[] = [];
  const bridge = new Bridge({
    postMessage: (message) => { order.push((message as { method: string }).method); },
    addEventListener: () => {},
  });
  const closed = () => order.push('closed');
  window.addEventListener(closeLoopDetailEvent, closed);
  try {
    await draw(loop({ mergedCommit: '7ca7005f61a4' }), null, bridge);
    order.length = 0;
    await press('loop-handoff-workmap');
    expect(order).toEqual(['closed', 'selectWorkspace', 'openWorkMap']);
  } finally {
    window.removeEventListener(closeLoopDetailEvent, closed);
  }
});
