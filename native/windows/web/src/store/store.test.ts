import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { devSnapshot } from '../bridge/devHost';
import type { AppState, RunSession, ToolPermissionRequest } from './models';
import type { ComposerState } from '../composer/types';
import { Store, DequeuedMemory, activeSessionId, applyPermission, emptyState, mergeSessions, queuedStarts, reduce, selectedSession, settlePending } from './store';
import { StartedGrace, newPendingRequest } from '../pending/requests';

const loaded = () => reduce(emptyState, { kind: 'snapshot', snapshot: devSnapshot() });
const pane = (id: string, title = id): RunSession => ({ ...devSnapshot().sessions[0]!, id, title });

describe('mergeSessions', () => {
  it('keeps the same array when nothing changed', () => {
    const sessions = [pane('a'), pane('b')];
    expect(mergeSessions(sessions, [], [])).toBe(sessions);
  });

  it('replaces a changed pane in place and keeps the others by reference', () => {
    const a = pane('a'), b = pane('b'), c = pane('c');
    const next = mergeSessions([a, b, c], [{ id: 'b', set: { title: 'renamed' } }], []);
    expect(next.map((s) => s.title)).toEqual(['a', 'renamed', 'c']);
    expect(next[0]).toBe(a);
    expect(next[2]).toBe(c);
  });

  it('drops removed panes and appends new ones', () => {
    const next = mergeSessions([pane('a'), pane('b')], [{ id: 'c', session: pane('c') }], ['a']);
    expect(next.map((s) => s.id)).toEqual(['b', 'c']);
  });

  it('ignores a patch for a pane it does not have', () => {
    const sessions = [pane('a')];
    expect(mergeSessions(sessions, [{ id: 'zz', set: { title: 'x' } }], []).map((s) => s.id)).toEqual(['a']);
  });

  it('follows the order when one comes', () => {
    const a = pane('a'), b = pane('b');
    const next = mergeSessions([a, b], [], [], ['b', 'a']);
    expect(next).toEqual([b, a]);
    expect(next[1]).toBe(a);
  });
});

describe('reduce', () => {
  it('ignores a delta before the snapshot', () => {
    expect(reduce(emptyState, { kind: 'delta', sessions: [{ id: 'x', session: pane('x') }], removed: [] })).toBe(emptyState);
  });

  it('applies a delta without touching unchanged panes', () => {
    const state = loaded();
    const [first, second] = state.snapshot!.sessions;
    const next = reduce(state, { kind: 'delta', sessions: [{ id: second!.id, set: { status: 'completed' } }], removed: [] });
    expect(next.snapshot!.sessions[0]).toBe(first);
    expect(next.snapshot!.sessions[1]!.status).toBe('completed');
    expect(next.snapshot!.theme).toBe('dark');
  });

  it('replaces every other field when the delta carries the state', () => {
    const state = loaded();
    const { sessions: _sessions, activeSessionId: _active, ...rest } = state.snapshot!;
    const changed: AppState = { ...rest, theme: 'light' };
    const next = reduce(state, { kind: 'delta', sessions: [], removed: [], state: changed });
    expect(next.snapshot!.theme).toBe('light');
    expect(next.snapshot!.activeSessionId).toBeUndefined();
    expect(next.snapshot!.sessions).toBe(state.snapshot!.sessions);
  });

  it('forgets a closed pane\'s records on a delta that removes it and on a whole snapshot without it (MC-298 step 5)', () => {
    const state = loaded();
    const [first, second] = state.snapshot!.sessions;
    const gone = first!.id, kept = second!.id;
    const withRecords = {
      ...state,
      ownSubmits: { [gone]: 2, [kept]: 1 },
      dequeued: { [gone]: [{ text: 'x', at: 1 }] },
      fills: { [gone]: { text: 'y', seq: 1 } },
      cards: { [gone]: [], [kept]: [] },
    };
    const afterDelta = reduce(withRecords, { kind: 'delta', sessions: [], removed: [gone] });
    expect(afterDelta.ownSubmits).toEqual({ [kept]: 1 });
    expect(afterDelta.dequeued).toEqual({});
    expect(afterDelta.fills).toEqual({});
    expect(Object.keys(afterDelta.cards)).toEqual([kept]);
    const resync = { ...state.snapshot!, sessions: state.snapshot!.sessions.filter((s) => s.id !== gone) };
    const afterSnapshot = reduce(withRecords, { kind: 'snapshot', snapshot: resync });
    expect(afterSnapshot.ownSubmits).toEqual({ [kept]: 1 });
    expect(Object.keys(afterSnapshot.cards)).toEqual([kept]);
    // A pane the page has records of but no snapshot ever had is not the snapshot's to forget.
    const unknown = reduce({ ...withRecords, cards: { later: [] } }, { kind: 'snapshot', snapshot: resync });
    expect(Object.keys(unknown.cards)).toEqual(['later']);
  });

  it('returns the same state for an empty delta', () => {
    const state = loaded();
    expect(reduce(state, { kind: 'delta', sessions: [], removed: [] })).toBe(state);
  });

  it('tracks activity from events and clears it when the run ends', () => {
    const activity = { id: 'a1', provider: 'claude', kind: 'command', state: 'running', summary: 'npm test' };
    let state = reduce(loaded(), { kind: 'event', event: { sessionId: 's2', type: 'activity', activity } });
    expect(state.activities.s2).toEqual(activity);
    state = reduce(state, { kind: 'event', event: { sessionId: 's2', type: 'status', status: 'completed' } });
    expect(state.activities.s2).toBeUndefined();
  });

  it('forgets a removed pane\'s activity and permissions', () => {
    let state = reduce(loaded(), { kind: 'event', event: { sessionId: 's2', type: 'activity', activity: { id: 'a', provider: 'claude', kind: 'command', state: 'running', summary: '' } } });
    state = reduce(state, { kind: 'delta', sessions: [], removed: ['s2'] });
    expect(state.snapshot!.sessions.map((s) => s.id)).toEqual(['s1']);
    expect(state.activities).toEqual({});
  });

  it('opens and closes the picture viewer, and closes it with its pane', () => {
    const picture = { url: 'data:image/png;base64,AA==', alt: 'shot.png', source: { paneId: 's2', hash: 'h' } };
    const open = reduce(loaded(), { kind: 'picture', picture });
    expect(open.picture).toBe(picture);
    expect(reduce(open, { kind: 'picture', picture })).toBe(open);
    expect(reduce(open, { kind: 'picture' }).picture).toBeUndefined();
    expect(reduce(open, { kind: 'delta', sessions: [], removed: ['s1'] }).picture).toBe(picture);
    expect(reduce(open, { kind: 'delta', sessions: [], removed: ['s2'] }).picture).toBeUndefined();
  });
});

describe('applyPermission', () => {
  const request = (id: string, state = 'pending'): ToolPermissionRequest => ({
    id, runId: 's1', toolUseId: 't' + id, toolName: 'Bash', inputJson: '{}', summary: 'ls', state, canAllow: true, canAnswerQuestions: false, canAnswerPlan: false,
  });

  it('adds pending requests in order and removes settled ones', () => {
    let state = applyPermission(emptyState, request('1'));
    state = applyPermission(state, request('2'));
    expect(state.permissions.s1!.map((r) => r.id)).toEqual(['1', '2']);
    state = applyPermission(state, request('1', 'allowed'));
    expect(state.permissions.s1!.map((r) => r.id)).toEqual(['2']);
    state = applyPermission(state, request('2', 'denied'));
    expect(state.permissions.s1).toBeUndefined();
  });
});

describe('Store', () => {
  it('tells listeners only when the state changes', () => {
    const store = new Store();
    let calls = 0;
    store.subscribe(() => calls++);
    store.dispatch({ kind: 'delta', sessions: [], removed: [] });
    expect(calls).toBe(0);
    store.dispatch({ kind: 'snapshot', snapshot: devSnapshot() });
    expect(calls).toBe(1);
    expect(selectedSession(store.getState().snapshot)?.id).toBe('s1');
  });
});

describe('the frame', () => {
  it('shows a chosen pane at once and forgets the choice once the host state has it', () => {
    let state = reduce(loaded(), { kind: 'choose', paneId: 's2' });
    expect(activeSessionId(state)).toBe('s2');
    const { sessions: _sessions, ...rest } = state.snapshot!;
    state = reduce(state, { kind: 'delta', sessions: [], removed: [], state: { ...rest, activeSessionId: 's2' } as AppState });
    expect(state.chosen).toBeUndefined();
    expect(activeSessionId(state)).toBe('s2');
  });
  it('keeps the dialogs the host asks for until one is answered or closed', () => {
    let state = reduce(loaded(), { kind: 'dialog', id: 1, dialog: { type: 'resumeChoice', provider: 'claude', title: 't', message: 'm', checking: true } });
    state = reduce(state, { kind: 'dialog', id: 2, dialog: { type: 'confirm', title: 'x', message: 'y', close: 'c', defaultPrimary: false } });
    state = reduce(state, { kind: 'dialogUpdate', id: 1, checking: false });
    expect(state.dialogs.map((d) => d.id)).toEqual([1, 2]);
    expect(state.dialogs[0]!.dialog.type === 'resumeChoice' && state.dialogs[0]!.dialog.checking).toBe(false);
    state = reduce(state, { kind: 'dialogClose', id: 2 });
    expect(state.dialogs.map((d) => d.id)).toEqual([1]);
  });
  it('keeps the latest clone progress per dialog until that dialog closes', () => {
    const sheet = { type: 'gitCreate' as const, title: 't', subtitle: 's', location: 'C:\\', labels: { name: '', location: '', choose: '', path: '', gitInit: '', create: '', cancel: '', url: '', urlPlaceholder: '', test: '', checking: '', reachable: '', openSetup: '', starting: '' } };
    let state = reduce(loaded(), { kind: 'dialog', id: 3, dialog: sheet });
    state = reduce(state, { kind: 'dialog', id: 4, dialog: sheet });
    state = reduce(state, { kind: 'gitProgress', id: 3, phase: 'receiving', percent: 10, fraction: 0.05, text: 'r 10' });
    state = reduce(state, { kind: 'gitProgress', id: 3, phase: 'resolving', percent: 50, fraction: 0.85, text: 'd 50' });
    state = reduce(state, { kind: 'gitProgress', id: 4, phase: 'starting', percent: 0, fraction: 0, text: 's' });
    expect(state.gitProgress?.[3]).toEqual({ phase: 'resolving', percent: 50, fraction: 0.85, text: 'd 50' });
    state = reduce(state, { kind: 'dialogClose', id: 3 });
    expect(state.gitProgress?.[3]).toBeUndefined();
    expect(state.gitProgress?.[4]?.text).toBe('s');
    // A late push for the closed sheet is dropped.
    state = reduce(state, { kind: 'gitProgress', id: 3, phase: 'checkout', percent: 90, fraction: 0.99, text: 'late' });
    expect(state.gitProgress?.[3]).toBeUndefined();
  });
});

describe('sent requests and view choices (natural submit)', () => {
  const at = Date.now();
  // The clock stands at Enter: a stand-in shown longer than its delay is held for its shortest time, which a busy machine would reach.
  beforeEach(() => { vi.useFakeTimers({ toFake: ['Date'], now: at }); });
  afterEach(() => { vi.useRealTimers(); });

  const add = (state = loaded()) => {
    const session = selectedSession(state.snapshot)!;
    return { session, state: reduce(state, { kind: 'pending', action: 'add', paneId: session.id, request: newPendingRequest(session, 'c1', 'store request words', at) }) };
  };

  it('adds a request on Enter and counts it as an own send', () => {
    const { session, state } = add();
    expect(state.pending[session.id]?.map((r) => r.clientId)).toEqual(['c1']);
    expect(state.ownSubmits[session.id]).toBe(1);
  });

  it('drops it on queued and keeps a started one until its entry comes with a delta', () => {
    const { session, state } = add();
    expect(reduce(state, { kind: 'pending', action: 'answer', paneId: session.id, clientId: 'c1', outcome: 'queued', message: '', at }).pending[session.id]).toBeUndefined();
    let started = reduce(state, { kind: 'pending', action: 'answer', paneId: session.id, clientId: 'c1', outcome: 'started', entryId: 'new-entry', runId: 'new-run', message: '', at });
    expect(started.pending[session.id]?.[0]?.phase).toBe('started');
    // The answer named a request the page drew: no second own count.
    expect(started.ownSubmits[session.id]).toBe(1);
    const added = { id: 'new-entry', kind: 'user' as const, text: 'store request words', timestamp: new Date(at).toISOString() };
    started = reduce(started, { kind: 'delta', sessions: [{ id: session.id, logs: { added: [added] } }], removed: [] });
    // A diagram pane waits for its run as well.
    expect(started.pending[session.id]?.[0]?.phase).toBe('started');
    const graphRun = { id: 'new-run', input: 'store request words', status: 'running', rootEntries: [], agents: [], resultEntries: [] };
    started = reduce(started, { kind: 'delta', sessions: [{ id: session.id, graphRuns: { added: [graphRun] } }], removed: [] });
    expect(started.pending[session.id]).toBeUndefined();
  });

  it('turns it failed with the message, and a new send takes its place', () => {
    const { session, state } = add();
    const failed = reduce(state, { kind: 'pending', action: 'answer', paneId: session.id, clientId: 'c1', outcome: 'blocked', message: 'no CLI', at: at + 5 });
    expect(failed.pending[session.id]?.[0]).toMatchObject({ phase: 'failed', message: 'no CLI' });
    const thrown = reduce(state, { kind: 'pending', action: 'fail', paneId: session.id, clientId: 'c1', message: 'gone', at: at + 5 });
    expect(thrown.pending[session.id]?.[0]).toMatchObject({ phase: 'failed', message: 'gone' });
    const next = reduce(failed, { kind: 'pending', action: 'add', paneId: session.id, request: newPendingRequest(session, 'c2', 'again', at + 10) });
    expect(next.pending[session.id]?.map((r) => r.clientId)).toEqual(['c2']);
  });

  it('moves the views to a start it drew no block for, and remembers a steer', () => {
    const state = loaded();
    const id = selectedSession(state.snapshot)!.id;
    const started = reduce(state, { kind: 'pending', action: 'answer', paneId: id, clientId: 'unknown', outcome: 'started', message: '', at });
    expect(started.ownSubmits[id]).toBe(1);
    const steered = reduce(state, { kind: 'pending', action: 'answer', paneId: id, clientId: 'unknown', outcome: 'steered', runId: 'run-1', message: '', at });
    expect(steered.steered).toEqual({ paneId: id, runId: 'run-1', seq: 1 });
  });

  it('forgets the requests of a pane that closed', () => {
    const { session, state } = add();
    expect(reduce(state, { kind: 'delta', sessions: [], removed: [session.id] }).pending[session.id]).toBeUndefined();
  });

  it('shows a view choice at once, keeps it until the host holds it, and takes it back on failure', () => {
    const state = loaded();
    const session = selectedSession(state.snapshot)!;
    const other = session.graphViewMode === 'timeline' ? 'diagram' : 'timeline';
    const chosen = reduce(state, { kind: 'view', paneId: session.id, choice: { presentation: other } });
    expect(chosen.views[session.id]).toEqual({ presentation: other });
    expect(reduce(chosen, { kind: 'view', paneId: session.id, choice: { presentation: other }, revert: true }).views[session.id]).toBeUndefined();
    const saved = reduce(chosen, { kind: 'delta', sessions: [{ id: session.id, set: { graphViewMode: other } }], removed: [] });
    expect(saved.views[session.id]).toBeUndefined();
    // A choice the host already holds is never kept.
    expect(reduce(state, { kind: 'view', paneId: session.id, choice: { presentation: session.graphViewMode ?? 'never-saved' } }).views[session.id]).toEqual(
      session.graphViewMode === undefined ? { presentation: 'never-saved' } : undefined);
  });

  it('counts a queued request that now runs (or 바로 실행) as an own send, by its words', () => {
    const state = loaded();
    const session = selectedSession(state.snapshot)!;
    const composer = (texts: string[]) => ({ paneId: session.id, queue: { held: [], items: texts.map((text, i) => ({ id: 'q' + i, text, attachments: [] })), waitsOnBackground: null } }) as unknown as ComposerState;
    let next = reduce(state, { kind: 'composer', state: composer(['queued words', 'later']) });
    // The host lets go of the first item, then its request entry comes.
    next = reduce(next, { kind: 'composer', state: composer(['later']) });
    expect(next.dequeued?.[session.id]?.map((item) => item.text)).toEqual(['queued words']);
    const entry = { id: 'qe', kind: 'user' as const, text: 'queued words', timestamp: new Date().toISOString() };
    next = reduce(next, { kind: 'delta', sessions: [{ id: session.id, logs: { added: [entry] } }], removed: [] });
    expect(next.ownSubmits[session.id]).toBe(1);
    expect(next.dequeued?.[session.id]).toBeUndefined();
    // Anyone else's request is not own.
    const other = { id: 'oe', kind: 'user' as const, text: 'from the phone', timestamp: new Date().toISOString() };
    expect(reduce(next, { kind: 'delta', sessions: [{ id: session.id, logs: { added: [other] } }], removed: [] }).ownSubmits[session.id]).toBe(1);
    // An item still in the queue that starts (the entry before the composer push) counts too.
    const still = { id: 'se', kind: 'user' as const, text: 'later', timestamp: new Date().toISOString() };
    expect(reduce(next, { kind: 'delta', sessions: [{ id: session.id, logs: { added: [still] } }], removed: [] }).ownSubmits[session.id]).toBe(2);
  });

  it('keeps the stand-in until the shown Mighty view has its own data for the run', () => {
    const { session, state } = add();
    let next = reduce(state, { kind: 'delta', sessions: [{ id: session.id, set: { agentViewMode: 'mighty', graphViewMode: 'timeline' } }], removed: [] });
    next = reduce(next, { kind: 'mighty', paneId: session.id, timeline: [] });
    next = reduce(next, { kind: 'pending', action: 'answer', paneId: session.id, clientId: 'c1', outcome: 'started', entryId: 'e2', runId: 'r2', message: '', at });
    const added = { id: 'e2', kind: 'user' as const, text: 'store request words', timestamp: new Date(at).toISOString() };
    const graphRun = { id: 'r2', input: 'store request words', status: 'running', rootEntries: [], agents: [], resultEntries: [] };
    next = reduce(next, { kind: 'delta', sessions: [{ id: session.id, logs: { added: [added] }, graphRuns: { added: [graphRun] } }], removed: [] });
    expect(next.pending[session.id]?.[0]).toMatchObject({ phase: 'arrived', arrivedRunIds: ['r2'] });
    const group = { runId: 'r2', ordinal: 1, title: 'Request 1', status: 'running', statusWord: 'Running', tone: 'run', input: 'store request words', tally: '', open: true, older: false, rows: [], resultFolds: false };
    next = reduce(next, { kind: 'mighty', paneId: session.id, timeline: [group] });
    expect(next.pending[session.id]).toBeUndefined();
  });

  it('settles a quiet pane once a started request is long overdue', () => {
    const { session, state } = add();
    const started = reduce(state, { kind: 'pending', action: 'answer', paneId: session.id, clientId: 'c1', outcome: 'started', entryId: 'never', message: '', at: Date.now() });
    expect(started.pending[session.id]).toHaveLength(1);
    expect(settlePending(started, Date.now() + StartedGrace + 100).pending[session.id]).toBeUndefined();
  });

  it('wakes itself at the deadline, with nothing pushed meanwhile', () => {
    vi.useFakeTimers();
    try {
      const store = new Store(loaded());
      const session = selectedSession(store.getState().snapshot)!;
      store.dispatch({ kind: 'pending', action: 'add', paneId: session.id, request: newPendingRequest(session, 'c1', 'quiet words', Date.now()) });
      store.dispatch({ kind: 'pending', action: 'answer', paneId: session.id, clientId: 'c1', outcome: 'started', entryId: 'never', message: '', at: Date.now() });
      vi.advanceTimersByTime(StartedGrace - 100);
      expect(store.getState().pending[session.id]).toHaveLength(1);
      vi.advanceTimersByTime(200);
      expect(store.getState().pending[session.id]).toBeUndefined();
    } finally {
      vi.useRealTimers();
    }
  });

  it('takes back a view choice the host answered for but did not take, at the next delta', () => {
    const state = loaded();
    const session = selectedSession(state.snapshot)!;
    const other = session.graphViewMode === 'timeline' ? 'diagram' : 'timeline';
    let next = reduce(state, { kind: 'view', paneId: session.id, choice: { presentation: other } });
    next = reduce(next, { kind: 'view', paneId: session.id, choice: { presentation: other }, saved: true });
    // Answered, but no delta yet: still shown.
    expect(next.views[session.id]).toEqual({ presentation: other, presentationSaved: true });
    next = reduce(next, { kind: 'delta', sessions: [{ id: session.id, set: { title: 'other change' } }], removed: [] });
    expect(next.views[session.id]).toBeUndefined();
  });

  it('does not count the past requests of a pane record sent whole again', () => {
    const state = loaded();
    const session = selectedSession(state.snapshot)!;
    const past = session.logs.find((entry) => entry.kind === 'user')!;
    const composer = { paneId: session.id, queue: { held: [], items: [{ id: 'q', text: past.text, attachments: [] }], waitsOnBackground: null } } as unknown as ComposerState;
    const next = reduce(reduce(state, { kind: 'composer', state: composer }), { kind: 'delta', sessions: [{ id: session.id, session: { ...session, title: 'again' } }], removed: [] });
    expect(next.ownSubmits[session.id]).toBeUndefined();
  });

  it('preserves unrelated store dictionary references when a delta removes no panes (and when removed panes are absent from a dictionary)', () => {
    let state = loaded();
    state = reduce(state, { kind: 'event', event: { sessionId: 's1', type: 'activity', activity: { id: 'a1', provider: 'claude', kind: 'tool', state: 'running', summary: 'work' } } });
    state = reduce(state, { kind: 'cards', paneId: 's1', cards: [] });
    state = reduce(state, { kind: 'fill', paneId: 's1', text: 'hello' });

    // Streaming delta with removed: [] preserves every per-pane dictionary reference.
    const streamed = reduce(state, {
      kind: 'delta',
      sessions: [{ id: 's1', logs: { added: [{ id: 'a-new', kind: 'assistant', text: 'chunk', timestamp: '2026-01-01T00:00:00Z' }] } }],
      removed: [],
    });
    expect(streamed.activities).toBe(state.activities);
    expect(streamed.permissions).toBe(state.permissions);
    expect(streamed.composers).toBe(state.composers);
    expect(streamed.cards).toBe(state.cards);
    expect(streamed.fills).toBe(state.fills);
    expect(streamed.mighty).toBe(state.mighty);

    // Removing s2 drops nothing from dictionaries that only hold s1, preserving their references too.
    const removedOther = reduce(streamed, { kind: 'delta', sessions: [], removed: ['s2'] });
    expect(removedOther.activities).toBe(streamed.activities);
    expect(removedOther.cards).toBe(streamed.cards);
    expect(removedOther.fills).toBe(streamed.fills);
  });

  it('short-circuits queuedStarts when there are no queued/dequeued items or no user entries, and respects expiry and held items', () => {
    const state = loaded();
    const session = selectedSession(state.snapshot)!;
    const now = 1_000_000;

    // No queued or dequeued entries: returns the exact same state even with a new user log entry.
    const userEntry = { id: 'u-new', kind: 'user' as const, text: 'hello', timestamp: '2026-01-01T00:00:00Z' };
    expect(queuedStarts(state, [{ id: session.id, logs: { added: [userEntry] } }], now, state.snapshot!.sessions)).toBe(state);

    // With a held queue item, an assistant-only delta short-circuits and returns the same state.
    const heldComposer = { paneId: session.id, queue: { held: [{ id: 'h1', text: 'held task', attachments: [] }], items: [], waitsOnBackground: null } } as unknown as ComposerState;
    const withHeld = reduce(state, { kind: 'composer', state: heldComposer });
    const assistantEntry = { id: 'a-stream', kind: 'assistant' as const, text: 'held task', timestamp: '2026-01-01T00:00:00Z' };
    expect(queuedStarts(withHeld, [{ id: session.id, logs: { added: [assistantEntry] } }], now, state.snapshot!.sessions)).toBe(withHeld);

    // A matching new user entry in logs.replaced bumps ownSubmits.
    const heldUserEntry = { id: 'u-held', kind: 'user' as const, text: '  held task  ', timestamp: '2026-01-01T00:00:00Z' };
    const matched = queuedStarts(withHeld, [{ id: session.id, logs: { replaced: [heldUserEntry] } }], now, state.snapshot!.sessions);
    expect(matched.ownSubmits[session.id]).toBe(1);

    // An expired dequeued entry does not trigger an ownSubmit.
    const withExpired = { ...state, dequeued: { [session.id]: [{ text: 'old task', at: now - DequeuedMemory - 1 }] } };
    const oldUserEntry = { id: 'u-old', kind: 'user' as const, text: 'old task', timestamp: '2026-01-01T00:00:00Z' };
    expect(queuedStarts(withExpired, [{ id: session.id, logs: { added: [oldUserEntry] } }], now, state.snapshot!.sessions)).toBe(withExpired);
  });

  it('never takes older entries the log window brings for a queued send that started (MC-329)', () => {
    const state = loaded();
    const session = selectedSession(state.snapshot)!;
    const now = 1_000_000;
    // The queue holds the words of a request the pane sent long ago, older than its window.
    const composer = { paneId: session.id, queue: { held: [], items: [{ id: 'q', text: 'run the tests', attachments: [] }], waitsOnBackground: null } } as unknown as ComposerState;
    const queued = reduce(state, { kind: 'composer', state: composer });
    const old = { id: 'u-long-ago', kind: 'user' as const, text: 'run the tests', timestamp: '2026-01-01T00:00:00Z' };
    const before = queued.snapshot!.sessions;
    // Prepended by a window that grew.
    expect(queuedStarts(queued, [{ id: session.id, logs: { prepended: [old] } }], now, before)).toBe(queued);
    // Placed before the known entries by an order.
    const order = [old.id, ...session.logs.map((entry) => entry.id)];
    expect(queuedStarts(queued, [{ id: session.id, logs: { added: [old], order } }], now, before)).toBe(queued);
    // Through the reducer, with the window's new size.
    const grown = reduce(queued, { kind: 'delta', sessions: [{ id: session.id, set: { logsBefore: 3 }, logs: { prepended: [old] } }], removed: [] });
    expect(grown.ownSubmits[session.id]).toBeUndefined();
    expect(selectedSession(grown.snapshot)!.logs[0]).toEqual(old);
    // A new entry after the known ones still counts.
    const fresh = { ...old, id: 'u-now' };
    expect(queuedStarts(queued, [{ id: session.id, logs: { added: [fresh], order: [...order, fresh.id] } }], now, before).ownSubmits[session.id]).toBe(1);
  });
});


describe('aim (MC-90)', () => {
  it('counts each ask so the same run can be asked for again', () => {
    const first = reduce(emptyState, { kind: 'aim', paneId: 'p1', runId: 'r1' });
    expect(first.aimed).toEqual({ paneId: 'p1', runId: 'r1', seq: 1 });
    const again = reduce(first, { kind: 'aim', paneId: 'p1', runId: 'r1' });
    expect(again.aimed?.seq).toBe(2);
    expect(reduce(again, { kind: 'aim', paneId: 'p2' }).aimed).toEqual({ paneId: 'p2', seq: 3 });
  });
});

describe('MC-301 delta revisions, resync, and frame batching', () => {
  it('tracks contiguous revisions, ignores stale deltas, flags resync on gaps or missing targets, and clears on snapshot', () => {
    const base = reduce(emptyState, { kind: 'snapshot', rev: 1, snapshot: devSnapshot() });
    expect(base.snapshotRev).toBe(1);
    expect(base.needsResync).toBeUndefined();
    const id = base.snapshot!.sessions[0]!.id;

    // Contiguous delta advances rev cleanly.
    const rev2 = reduce(base, { kind: 'delta', rev: 2, baseRev: 1, sessions: [{ id, set: { title: 'Updated' } }], removed: [] });
    expect(rev2.snapshotRev).toBe(2);
    expect(rev2.needsResync).toBeUndefined();
    expect(rev2.snapshot!.sessions[0]!.title).toBe('Updated');

    // Stale delta (rev <= snapshotRev) is ignored.
    const stale = reduce(rev2, { kind: 'delta', rev: 2, baseRev: 1, sessions: [{ id, set: { title: 'Old' } }], removed: [] });
    expect(stale).toBe(rev2);

    // Revision gap (baseRev !== snapshotRev) flags needsResync without mutating snapshot.
    const gap = reduce(rev2, { kind: 'delta', rev: 4, baseRev: 3, sessions: [{ id, set: { title: 'Skipped' } }], removed: [] });
    expect(gap.needsResync).toBe(true);
    expect(gap.snapshot).toBe(rev2.snapshot);
    expect(gap.snapshotRev).toBe(2);

    // Target id missing for an append patch also flags needsResync.
    const missingTarget = reduce(rev2, {
      kind: 'delta',
      rev: 3,
      baseRev: 2,
      sessions: [{ id, logs: { appended: [{ id: 'does-not-exist', append: 'x' }] } }],
      removed: [],
    });
    expect(missingTarget.needsResync).toBe(true);
    expect(missingTarget.snapshot).toBe(rev2.snapshot);

    // Full snapshot clears needsResync and updates snapshotRev.
    const recovered = reduce(gap, { kind: 'snapshot', rev: 5, snapshot: devSnapshot() });
    expect(recovered.needsResync).toBeUndefined();
    expect(recovered.snapshotRev).toBe(5);
  });

  it('coalesces subscriber notifications inside Store.batch()', () => {
    const store = new Store();
    let notifications = 0;
    store.subscribe(() => { notifications += 1; });

    store.batch(() => {
      store.dispatch({ kind: 'snapshot', rev: 1, snapshot: devSnapshot() });
      const id = store.getState().snapshot!.sessions[0]!.id;
      store.dispatch({ kind: 'delta', rev: 2, baseRev: 1, sessions: [{ id, set: { title: 'Batched' } }], removed: [] });
      store.dispatch({ kind: 'event', event: { sessionId: id, type: 'activity', activity: { id: 'a1', provider: 'claude', kind: 'tool', state: 'running', summary: 'read' } } });
    });

    expect(notifications).toBe(1);
    expect(store.getState().snapshot!.sessions[0]!.title).toBe('Batched');
    expect(store.getState().activities[store.getState().snapshot!.sessions[0]!.id]?.id).toBe('a1');
  });
});

describe('Mighty Pet task and result navigation', () => {
  it('opens a local result once and keeps an old pane from consuming a newer selection', () => {
    const result = { workspaceId:'workspace', path:'output/test.html', origin:'origin-token' };
    const first = reduce(loaded(), { kind:'select', paneId:'a', result });
    expect(first.petResult).toEqual({ paneId:'a', seq:1, ...result });
    const next = reduce(first, { kind:'select', paneId:'a', result });
    expect(reduce(next, { kind:'petResultOpened', seq:1 })).toBe(next);
    expect(reduce(next, { kind:'petResultOpened', seq:2 }).petResult).toBeUndefined();
    expect(reduce(next, { kind:'select', paneId:'b' }).petResult).toBeUndefined();
  });

  it('keeps different computers’ loops separate and clears an old preview on focus', () => {
    const first = reduce(loaded(), { kind:'select', paneId:'a', loopId:'loop' });
    expect(first.selected?.loopKey).toBe('loop');
    const remote = reduce(first, { kind:'select', paneId:'mirror', loopId:'loop', connectionId:'computer' });
    expect(remote.selected?.loopKey).toBe('remote:computer:loop');
    expect(reduce(remote, { kind:'select', paneId:'a' }).selected?.loopKey).toBeUndefined();
  });
});
