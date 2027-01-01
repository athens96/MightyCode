import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import ko from '@locales/ko.json';
import { ServicesContext, type AppServices } from '../app/context';
import { translator } from '../i18n/locale';
import { blockExtras } from '../mighty/extras';
import { emptyResultIds, makeLayout, nodeId } from '../mighty/layout';
import { reportGroups } from '../mighty/reportGroups';
import type { AppSnapshot, LogEntry, MightyGraphRun, RunSession } from '../store/models';
import { Timeline } from '../mighty/Timeline';
import { Store } from '../store/store';
import { Entry } from './Entry';
import { reportRows } from './reports';

const names = ['권한 검토', '루프 복구', '작업 현황', '모바일 상태', '파일 보호', '모바일 상태', '작업 현황', '파일 보호',
  '캐시 검토', '파일 보호', '캐시 호환성', '소스 검토', '캐시 호환성', '캐시 호환성'];
const notice = (id: string, child: string, revision: number) => `[Mighty Code notice ${id}] Your child ${child} reported revision ${revision}.`;
const sequence = names.map((name, i) => notice('n' + i, 'c' + names.indexOf(name), names.slice(0, i + 1).filter((other) => other === name).length));
const row = (id: string, text: string, kind: LogEntry['kind'] = 'user'): LogEntry => ({ id, text, kind, timestamp: '' });
/** The rows drawn once the history under the card of row `at` is opened. */
const reopened = (entries: LogEntry[], at: string) => reportRows(entries, new Set([reportRows(entries, new Set()).requests.get(at)!])).logs;
const run = (id: string, input: string): MightyGraphRun => ({
  id, input, status: 'completed', finalOutput: 'answer ' + id, agents: [], rootEntries: [], resultEntries: [],
});

describe('request reports', () => {
  it('renders one summary for fourteen deliveries with the eight real titles and per-child revisions', () => {
    const entries = [row('ask', 'review'), ...sequence.flatMap((text, i) => [row('n' + i, text), row('a' + i, 'reply ' + i, 'assistant')])];
    const { logs, summaries } = reportRows(entries, new Set());
    expect(logs.map((e) => e.id)).toEqual(['ask', 'n13', 'a13']);
    const summary = summaries.get('n13')!;
    expect(summary.history.map((n) => n.raw)).toEqual(sequence);
    expect(summary.latest.map((n) => n.revision)).toEqual([1, 1, 2, 2, 3, 1, 3, 1]);
    const store = new Store();
    const sessions = names.map((title, i) => ({ title, id: 'c' + i, logs: [] }));
    store.dispatch({ kind: 'snapshot', snapshot: { sessions } as unknown as AppSnapshot });
    const services = { store, t: translator([ko]) } as unknown as AppServices;
    const element = createElement(Entry, { reports: summary, entry: logs[1]!, paneId: 'p', provider: 'codex', shell: false, live: false, expanded: true, onToggle: () => {} });
    const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, element));
    expect(html).toContain('창 8개에서 받은 알림 14건');
    expect(html).toContain('3차 보고');
    expect([...html.split('<ol>')[1]!.matchAll(/class="notice-chip-title">([^<]+)/g)].map((m) => m[1])).toEqual(names);
    expect(reopened(entries, 'n13')).toEqual(entries);
  });

  it('keeps mixed sends, images, failures, tool output and new requests separate', () => {
    const image = { ...row('img', 'photo', 'image'), images: [{ hash: 'image', mediaType: 'image/png', source: 'photo', width: 5, height: 5, bytes: 1 }] };
    const entries = [
      row('a', sequence[0]!), row('old', 'first answer', 'assistant'), image, row('b', sequence[1]!), row('replacement', 'second answer', 'assistant'),
      row('mixed', sequence[2] + '\n\nfollow up'), row('err', 'failure', 'error'), row('more', sequence[3]!),
      row('ask', 'new request'), row('tool', sequence[0]!, 'output'), row('next', sequence[4]!),
      { ...row('human', sequence[5]!), source: { kind: 'phone' } },
    ];
    const { logs, summaries, requests, owners } = reportRows(entries, new Set());
    expect([...summaries.keys()]).toEqual(['b', 'more', 'next']);
    expect(logs).toEqual(entries.slice(2));
    expect(owners.get('old')).toBe(requests.get('b'));
    expect(reopened(entries, 'b')).toEqual(entries);
    expect(reportRows([row('x', sequence[1] + ' my prompt')], new Set()).summaries.size).toBe(0);
  });

  it('keeps approval waits and unrelated failures until a newer report arrives from that child', () => {
    const wait = "[Mighty Code notice w] Your child c0's run stopped waiting for permission: its agent refused actions it was not allowed to run, and its report revision is still 1. It has not failed. Call child_status to see the refused actions and its mode; once a human allows them on the child's card or changes its mode, send it a follow_up to carry on.";
    const failure = '[Mighty Code notice f] Your child failed could not be started.';
    const entries = [row('a', sequence[0]!), row('b', wait), row('c', failure), row('d', sequence[0]!)];
    expect(reportRows(entries, new Set()).summaries.get('d')!.latest.map((n) => n.outcome)).toEqual(['waitingForPermission', 'failedToStart']);
    const result = reportRows([...entries, row('e', notice('e', 'c0', 2))], new Set()).summaries.get('e')!;
    expect(result.latest.map((n) => n.outcome)).toEqual(['reported', 'failedToStart']);
    expect(result.history[1]!.raw).toBe(wait);
  });

  it('folds only recovered calls of this request and never copies tool output into the report', () => {
    const tool = (id: string, state: string, call: string) => ({ ...row(id, '', 'system'),
      activity: { id: call, state, kind: 'tool', provider: 'codex', summary: 'check', output: 'sensitive' } });
    const entries = [row('a', sequence[0]!), tool('err', 'error', 'retry'), tool('other', 'error', 'open'),
      tool('wait', 'waiting', 'approval'), tool('ok', 'completed', 'retry'), row('b', sequence[1]!),
      row('new', 'next request'), tool('late', 'completed', 'open')];
    const { logs, summaries } = reportRows(entries, new Set());
    expect(logs.map((e) => e.id)).toEqual(['other', 'wait', 'ok', 'b', 'new', 'late']);
    expect(JSON.stringify(summaries.get('b'))).not.toContain('sensitive');
    expect(reopened(entries, 'b')).toEqual(entries);
  });

  it('keeps earlier attempts of a repeated test available without treating another command as recovery', () => {
    const test = (id: string, summary: string, state: string, call = id) => ({ ...row(id, '', 'system'),
      activity: { id: call, state, kind: 'command', provider: 'claude', summary } });
    const entries = [row('ask', 'check'), test('first', 'npm test', 'error', 'passed'), row('n', sequence[0]!),
      test('second', 'npm test', 'error', 'passed'), test('different', 'npm test -- auth', 'error'),
      test('passed', 'npm test', 'completed'), row('text', 'next'), test('new', 'npm test -- auth', 'completed')];
    expect(reportRows(entries, new Set()).logs.map((e) => e.id)).toEqual(['ask', 'n', 'different', 'passed', 'text', 'new']);
    expect(reopened(entries, 'n')).toEqual(entries);
  });

  it('does not treat the same command in another call as a retry of an earlier failure', () => {
    const test = (id: string, state: string) => ({ ...row(id, '', 'system'),
      activity: { id, state, kind: 'command', provider: 'claude', summary: 'npm test' } });
    const entries = [row('ask', 'test both folders'), test('folder-a', 'error'), test('folder-b', 'completed'), row('n', sequence[0]!)];
    expect(reportRows(entries, new Set()).logs).toEqual(entries);
  });

  it('keeps the latest answer through unanswered notices, commentary, rejection and a later user request', () => {
    const failure = '[Mighty Code notice f] Your child failed could not be started.';
    const entries = [row('ask', 'test'), row('a', sequence[0]!), row('result', '[result](report.md)', 'assistant'),
      row('b', sequence[1]!), row('blank', '   ', 'assistant'), { ...row('comment', 'checking', 'assistant'), phase: 'commentary' as const },
      row('c', failure), row('refusal', 'permission refused', 'assistant'), row('error', 'denied', 'error'), row('ask2', 'next')];
    const { logs, summaries } = reportRows(entries, new Set());
    expect(logs.map((e) => e.id)).toEqual(['ask', 'result', 'blank', 'comment', 'c', 'refusal', 'error', 'ask2']);
    expect(summaries.get('c')!.history).toHaveLength(3);
    expect(reopened(entries, 'c')).toEqual(entries);
  });

  it('names an opened history by its request, whichever rows come or leave', () => {
    const all = [row('ask', 'split'), row('a0', 'delegated', 'assistant'),
      ...[1, 2, 3].flatMap((n) => [row('n' + n, sequence[n]!), row('a' + n, 'merged ' + n, 'assistant')]),
      row('ask2', 'else'), row('b0', 'on it', 'assistant'), row('n4', sequence[4]!), row('b1', 'merged 4', 'assistant')];
    let opened = new Set<string>();
    let keys: ReadonlyMap<string, string> | undefined;
    const pass = (from: number, to: number) => {
      const next = reportRows(all.slice(from, to), opened, keys);
      keys = next.keys;
      return { ...next, shown: next.logs.map((e) => e.id) };
    };
    const ids = (from: number, to: number) => all.slice(from, to).map((e) => e.id);
    // Opened while the window begins in the middle of the request.
    expect(pass(1, 4).shown).toEqual(['n1', 'a1']);
    opened = new Set([pass(1, 4).requests.get('n1')!]);
    expect(pass(1, 4).shown).toEqual(ids(1, 4));
    expect(pass(1, 6).shown).toEqual(ids(1, 6));
    // The request's own row comes with older ones, then the window leaves every row of a card behind.
    expect(pass(0, 6).shown).toEqual(ids(0, 6));
    expect(pass(5, 6).requests.size).toBe(0);
    expect(pass(5, 8).shown).toEqual(ids(5, 8));
    // Another request keeps its own state.
    expect(pass(5, 12).shown).toEqual([...ids(5, 9), 'n4', 'b1']);
    opened = new Set();
    expect(pass(0, 12).shown).toEqual(['ask', 'n3', 'a3', 'ask2', 'n4', 'b1']);
  });

  it('uses one request per attachment or mixed prompt and retains the last real graph result', () => {
    const image = { hash: 'abc', mediaType: 'image/png', source: 'photo', width: 5, height: 5, bytes: 1 };
    const attached = { ...row('u', sequence[1]!), images: [image], source: { kind: 'agent' } };
    const mixed = row('mixed', sequence[2] + '\n\ncheck another file');
    const entries = [row('a', sequence[0]!), attached, mixed, row('b', sequence[3]!)];
    const runs = entries.map((e) => ({ ...run(e.id, e.text), rootEntries: [e] }));
    const graph = reportGroups(runs);
    expect(graph.attachments.get('u')).toBe(attached);
    const layout = makeLayout(runs, '', false, new Set(), { splitsExecution: true });
    const extras = blockExtras({ layout, runs, inputs: null, draft: '', planHistory: undefined, resultSize: undefined, planText: undefined, latest: null }, new Map());
    expect(extras.get(nodeId('u', 'request'))?.attachedRequest).toBe(attached);
    expect([...graph.summaries.keys()]).toEqual(['a', 'u', 'b']);
    expect([...graph.summaries.values()]).toEqual([...reportRows(entries, new Set()).summaries.values()]);
    const failed = '[Mighty Code notice f] Your child failed could not be started.';
    const later = [run('answer', sequence[0]!), { ...run('blank', sequence[1]!), finalOutput: '' },
      { ...run('error', sequence[2]!), status: 'error' }, run('rejection', failed)];
    expect(reportGroups(later).previous.size).toBe(0);
    expect([...reportGroups([...later, run('replacement', sequence[3]!)]).previous]).toEqual(['answer']);
  });

  it('renders a separate timeline group for an image send and counts an echoed notice once per request', () => {
    const image = { hash: 'abc', mediaType: 'image/png', source: 'photo', width: 5, height: 5, bytes: 1 };
    const attached = { ...row('img', sequence[1]!), images: [image] };
    const runs = [run('a', sequence[0]!), run('echo', sequence[0]!), { ...run('img', sequence[1]!), rootEntries: [attached] }];
    const session = { id: 'parent', provider: 'claude', graphRuns: runs } as RunSession;
    const groups = runs.map((r, i) => ({ runId: r.id, ordinal: i + 1, title: 'Request', status: 'completed',
      statusWord: '', tone: 'done', input: r.input, tally: '', open: false, older: false, rows: [], resultFolds: false, result: r.finalOutput }));
    const services = { store: new Store(), t: translator([ko]) } as unknown as AppServices;
    const element = createElement(Timeline, { session, groups, older: [] });
    const html = renderToStaticMarkup(createElement(ServicesContext.Provider, { value: services }, element));
    expect(html.match(/창 1개에서 받은 알림 1건/g)).toHaveLength(2);
    expect(html).toContain('첨부 파일만 전송');
    expect(html).toContain('class="thumbnails"');
    const chat = reportRows([row('a', sequence[0]!), row('echo', sequence[0]!), attached], new Set());
    expect([...chat.summaries.values()].map((summary) => summary.history.length)).toEqual([1, 1]);
  });

  describe('the diagram card of a request while its newest report is worked on', () => {
    const wait = "[Mighty Code notice w] Your child c7's run stopped waiting for permission: its agent refused actions it was not allowed to run, and its report revision is still 0. It has not failed. Call child_status to see the refused actions and its mode; once a human allows them on the child's card or changes its mode, send it a follow_up to carry on.";
    const working = (id: string, input: string): MightyGraphRun => ({ ...run(id, input), status: 'running', finalOutput: undefined });
    /** Every block that holds a card, in either view of the diagram, with how many notices it counts. */
    const cards = (runs: MightyGraphRun[]) => {
      const emptyResults = emptyResultIds(runs, () => undefined);
      const [plain, roles] = [null, { opened: new Set<string>() }].map((fanOut) => {
        const layout = makeLayout(runs, '', runs.some((r) => r.status === 'running'), new Set(), { splitsExecution: true, fanOut, emptyResults });
        const extras = blockExtras({ layout, runs, inputs: null, draft: '', planHistory: undefined, resultSize: undefined, planText: undefined, latest: null, emptyResults }, new Map());
        return layout.nodes.flatMap(({ id, compact }) => {
          const { reports, empty } = extras.get(id)!;
          // A folded card and an empty result draw no body: a summary there would be seen by nobody.
          if (reports) expect({ id, compact, empty }).toEqual({ id, compact: undefined, empty: undefined });
          return reports ? [[id, reports.history.length]] : [];
        });
      });
      expect(roles).toEqual(plain);
      return plain;
    };

    it('stays on the last answered block and moves once, to the new answer', () => {
      const first = [run('ask', 'split'), run('r1', sequence[0]!)];
      expect(cards([first[0]!, working('r1', sequence[0]!)])).toEqual([[nodeId('ask', 'result'), 1]]);
      expect(cards(first)).toEqual([[nodeId('r1', 'result'), 1]]);
      const later = [...first, working('r2', wait)];
      expect(cards(later)).toEqual([[nodeId('r1', 'result'), 2]]);
      expect(cards([...later, working('r3', sequence[1]!)])).toEqual([[nodeId('r1', 'result'), 3]]);
      expect(cards([...first, run('r2', wait)])).toEqual([[nodeId('r2', 'result'), 2]]);
      // Ended, with a block of its own still under way: no result block yet.
      const ending = { ...run('r2', wait), agents: [{ id: 'x', kind: 'agent', title: '', input: '', status: 'running', entries: [] }] } as unknown as MightyGraphRun;
      expect(cards([...first, ending])).toEqual([[nodeId('r1', 'result'), 2]]);
    });

    it('opens an answer of no words to hold it', () => {
      const silent = { ...run('ask', 'split'), finalOutput: '' };
      expect(cards([silent, working('r1', sequence[0]!)])).toEqual([[nodeId('ask', 'result'), 1]]);
      expect([...emptyResultIds([silent, run('next', 'else')], () => undefined)]).toEqual([nodeId('ask', 'result')]);
    });

    it('is on the request itself while nothing of it is answered, a steered one and one that begins the loaded runs', () => {
      const steered = working('ask', 'split');
      steered.agents.push({ id: 's', kind: 'steer', input: sequence[0]!, title: '', status: 'completed', entries: [] });
      const echoed = { ...run('ask:notice:1', sequence[0]!), noticeRun: true, finalOutput: '' };
      expect(cards([steered, echoed])).toEqual([[nodeId('ask', 'request'), 1]]);
      expect(cards([working('r1', sequence[0]!)])).toEqual([[nodeId('r1', 'request'), 1]]);
    });

    it('keeps one card for each request, and the folds and the timeline as they were', () => {
      const runs = [run('ask', 'split'), run('r1', sequence[0]!), run('r2', sequence[1]!), run('ask2', 'else'), working('r3', sequence[2]!)];
      expect(cards(runs)).toEqual([[nodeId('r2', 'result'), 2], [nodeId('ask2', 'result'), 1]]);
      const { summaries, previous, requests } = reportGroups(runs);
      expect([...summaries.keys()]).toEqual(['r2', 'r3']);
      expect([...previous]).toEqual(['ask', 'r1']);
      expect(requests.get('r3')).toEqual({ id: 'ask2', summary: 'r3', answer: 'ask2' });
    });
  });

  it('leaves room for the summary even when the final run returned no text', () => {
    const result = { ...run('empty', sequence[1]!), finalOutput: '' };
    expect(emptyResultIds([result], () => undefined).size).toBe(0);
  });

  it('joins queued runs and Claude steers without counting a mirrored notice twice or losing its request', () => {
    const first = run('r', 'request');
    first.agents.push({ id: 'agent', kind: 'steer', input: sequence[0]!, title: '', status: 'completed', entries: [] });
    const runs = [first, { ...run('r:notice:1', sequence[0]!), noticeRun: true }, ...sequence.slice(1).map((text, i) => run('q' + i, text)),
      run('r2', 'next request'), { ...run('bad', sequence[1]!), status: 'error' }, run('later', sequence[2]!)];
    const { summaries, previous } = reportGroups(runs);
    expect([...summaries.keys()]).toEqual(['q12', 'later']);
    expect(summaries.get('q12')!.history.map((n) => n.raw)).toEqual(sequence);
    expect(summaries.get('later')!.history).toHaveLength(2);
    expect(previous.has('bad')).toBe(false);
    expect(previous.has('q1')).toBe(true);
    const layout = makeLayout(runs, '', false, new Set(), { splitsExecution: true });
    const extras = blockExtras({ layout, runs, inputs: null, draft: '', planHistory: undefined, resultSize: undefined, planText: undefined, latest: null }, new Map());
    expect([...extras.values()].filter((e) => e.reports)).toHaveLength(2);
    expect(extras.get(nodeId('q1', 'result'))).toMatchObject({ previousReport: true, finalOutput: 'answer q1' });
    expect(extras.get(nodeId('q12', 'result'))!.reports!.history.map((n) => n.raw)).toEqual(sequence);
    expect(extras.get(nodeId('bad', 'result'))!.previousReport).toBeUndefined();
  });
});
