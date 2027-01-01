// @vitest-environment jsdom
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import type { LogEntry, MightyGraphRun, RunSession } from '../store/models';
import { Store } from '../store/store';
import { Timeline } from './Timeline';
import type { TimelineGroup } from './types';

const notice = (n: number, child = 0, revision = n) => `[Mighty Code notice n${n}] Your child c${child} reported revision ${revision}.`;
const waiting = "[Mighty Code notice wait] Your child c6's run stopped waiting for permission: its agent refused actions it was not allowed to run, and its report revision is still 3. It has not failed. Call child_status to see the refused actions and its mode; once a human allows them on the child's card or changes its mode, send it a follow_up to carry on.";
const entry = (id: string, text: string, kind: LogEntry['kind']): LogEntry => ({ id, text, kind, timestamp: '' });
const run = (id: string, input: string, source = 'agent', finalOutput = 'answer-' + id): MightyGraphRun => ({
  id, input, source: { kind: source }, status: 'completed', rootEntries: [entry(id + '-u', input, 'user')], agents: [],
  finalOutput, resultEntries: finalOutput ? [entry(id + '-a', finalOutput, 'assistant')] : [],
});
const group = (r: MightyGraphRun, index: number): TimelineGroup => ({
  runId: r.id, ordinal: index + 1, title: '요청 ' + (index + 1), status: r.status, statusWord: '', tone: 'done', input: r.input,
  tally: '', open: false, older: false, resultNodeId: r.id + '-result', resultTone: 'done', result: r.finalOutput, resultFolds: false,
  rows: [
    { nodeId: r.id + '-main', kind: 'main', kindLabel: '', title: 'input', status: 'idle', tone: 'idle', ring: false, statusWord: '', input: r.input },
    { nodeId: r.id + '-work', kind: 'execution', kindLabel: '', title: 'work', status: r.status, tone: 'done', ring: false, statusWord: '' },
  ],
});

describe('timeline report history', () => {
  let host: HTMLDivElement;
  let root: ReturnType<typeof createRoot>;
  let store: Store;
  const aim = vi.fn();
  const draw = async (runs: MightyGraphRun[], groups = runs.map(group), aimedRunId?: string) => {
    const services = { store, bridge: { call: async () => null }, t: translator([ko]) } as unknown as AppServices;
    const session = { id: 'p', provider: 'codex', graphRuns: runs } as RunSession;
    await act(async () => root.render(createElement(ServicesContext.Provider, { value: services },
      createElement(Timeline, { session, groups, aimedRunId, older: [], onOpenRow: aim }))));
  };
  const visible = () => [...host.querySelectorAll<HTMLElement>('.timeline-group')].map((element) => element.dataset.runId);
  const toggle = (selector = '.report-summary summary') => act(async () => host.querySelector<HTMLElement>(selector)!.click());

  beforeEach(() => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
    vi.stubGlobal('CSS', { escape: (id: string) => id });
    store = new Store();
    host = document.createElement('div');
    host.style.width = '390px';
    document.body.append(host);
    root = createRoot(host);
  });
  afterEach(async () => {
    await act(async () => root.unmount());
    host.remove();
    vi.unstubAllGlobals();
  });

  it('shows the request and latest reply, retains it through a wait and reopens every turn in order', async () => {
    const children = [0, 1, 2, 3, 4, 3, 2, 4, 5, 4, 6, 7, 6, 6];
    const runs = [run('ask', 'review', 'desktop'), ...children.map((child, i) => run('r' + (i + 1),
      notice(i + 1, child, children.slice(0, i + 1).filter((c) => c === child).length), 'agent', i === 13 ? '[latest](https://example.org/result)' : undefined))];
    runs[2]!.rootEntries.push(entry('work', 'activity-r2', 'assistant'));
    await draw(runs);
    expect(visible()).toEqual(['ask', 'r14']);
    expect(host.querySelectorAll('.report-summary')).toHaveLength(1);
    expect(host.textContent).toContain('창 8개에서 받은 알림 14건');
    const list = [...runs, run('wait', waiting, 'agent', '')];
    await draw(list);
    expect(visible()).toEqual(['ask', 'r14', 'wait']);
    expect(host.querySelector('[data-url="https://example.org/result"]')).not.toBeNull();
    expect(host.textContent).toContain('승인 대기 1건');
    await toggle();
    expect(visible()).toEqual(list.map((r) => r.id));
    expect(host.querySelectorAll('.report-summary li')).toHaveLength(15);
    for (const prior of runs.slice(1, -1)) {
      expect(host.textContent).toContain(prior.finalOutput);
      expect(host.textContent).toContain(prior.input);
    }
    const opened = list.map(group);
    opened[2]!.open = true;
    await draw(list, opened);
    await toggle('[data-node-id="r2-work"] .timeline-card-head');
    expect(aim).toHaveBeenCalledWith('r2-work');
    await toggle();
    expect(visible()).toEqual(['ask', 'r2', 'r14', 'wait']);
    expect(host.textContent).toContain('activity-r2');
    await draw(list);
    expect(visible()).toEqual(['ask', 'r14', 'wait']);
  });

  it('keeps active, failed, unanswered, ambiguous and targeted rows and separates mixed and attached requests', async () => {
    const runs = [run('ask', 'review', 'desktop'), run('old', notice(1)), run('target', notice(2)),
      run('failed', notice(3)), run('running', notice(4)), run('question', notice(5)), run('activity', notice(6)),
      run('unknown', notice(7)), run('blank', notice(8), 'agent', ''), run('last', notice(9)),
      run('image', notice(10)), run('more', notice(11)), run('mixed', notice(12) + '\n\nnew words', 'phone'),
      run('next', 'next request', 'desktop'), run('past', notice(13)), run('final', notice(14))];
    runs[3]!.status = 'error';
    runs[4]!.status = 'running';
    runs[6]!.rootEntries.push({ ...entry('cmd', '', 'system'), activity: { id: 'a', provider: 'codex', kind: 'command', state: 'error', summary: 'test', output: 'private-output' } });
    runs[7]!.source = undefined;
    runs[10]!.rootEntries[0]!.images = [{ hash: 'a', mediaType: 'image/png', width: 1, height: 1, bytes: 1, source: 'shot' }];
    const groups = runs.map(group);
    groups[5]!.rows[1]!.kind = 'question';
    await draw(runs, groups, 'target');
    expect(visible()).toEqual(runs.map((r) => r.id).filter((id) => id !== 'old' && id !== 'past'));
    expect(host.textContent).toContain('new words');
    expect(host.textContent).not.toContain('private-output');
    expect(host.querySelector('.thumbnails')).not.toBeNull();
    await toggle('[data-run-id="last"] .report-summary summary');
    expect(visible()).toContain('old');
    expect(visible()).not.toContain('past');
    expect(runs[6]!.rootEntries[1]!.activity!.state).toBe('error');
  });

  it('keeps the last available result while host and graph catch up and does not fold unsettled work', async () => {
    const runs = [run('ask', 'review', 'desktop'), run('old', notice(1)), run('cmd', notice(2)),
      run('step', notice(3)), run('wait', waiting), run('later', notice(5))];
    runs[3]!.steps = [{ key: 'test', content: 'check', status: 'in_progress' }];
    const groups = runs.map(group);
    groups[2]!.rows[1]!.status = 'running';
    await draw(runs, groups.slice(0, -1));
    expect(visible()).toContain('old');
    await draw(runs, groups);
    expect(visible()).toEqual(['ask', 'cmd', 'step', 'wait', 'later']);
    expect(groups[2]!.rows[1]!.status).toBe('running');
    await toggle();
    const next = [...runs, run('latest', notice(6))];
    const updated = next.map(group);
    updated[2] = groups[2]!;
    await draw(next, updated);
    expect(visible()).toEqual(next.map((r) => r.id));
    expect(host.querySelector('.report-summary details')?.hasAttribute('open')).toBe(true);
    await toggle();
    expect(visible()).toEqual(['ask', 'cmd', 'step', 'wait', 'latest']);
  });
});
