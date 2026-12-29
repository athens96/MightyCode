import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { utf8Encode } from '@/api/relay/crypto';
import type { MobileSessionSummary } from '@/api/types';
import { parseBots } from '@/lib/bots';
import { parseLoops } from '@/lib/loops';
import {
  appReadings, createWidgetReadings, followPushWidget, parsePushWidget, readingSaver, widgetFromReadings,
  type WidgetReading,
} from '@/lib/glance/push-widget';
import { hostTasks, summarize } from '@/lib/glance/model';
import { refreshWidget, type RefreshDeps } from '@/lib/glance/refresh';
import { widgetSnapshot, type WidgetSnapshot } from '@/lib/glance/widget';
import { parseAnyPushMessage } from '@/lib/push/message';
import { host, now, pane, paired, salt, state, usage } from './glance-fixtures';

jest.mock('expo', () => ({ requireOptionalNativeModule: () => null }));

/** An in-memory keychain. */
function memory() {
  const items = new Map<string, string>();
  return {
    items,
    getItemAsync: async (key: string) => items.get(key) ?? null,
    setItemAsync: async (key: string, value: string) => { items.set(key, value); },
    deleteItemAsync: async (key: string) => { items.delete(key); },
  };
}

const priced = () => ({
  ...usage(),
  models: [
    { provider: 'codex', model: 'gpt-6.3', tokens: 72_000, costUsd: 1.5 },
    { provider: 'claude', model: 'sonnet', tokens: 28_000, costUsd: 3 },
  ],
  weekCostUsd: [1, 2, 3, 4, 5, 6, 4.5],
});

/** No names: what the widget shows until the user opts in. */
const hidden = { salt, showNames: false };

const pushed = (fields: Record<string, unknown> = {}) => ({ ...priced(), tasks: 3, waiting: 1, ...fields });

describe('MC-433: the widget follows pushes with the app closed', () => {
  it('reads a push summary as the glance it is plus its two counts', () => {
    const parsed = parsePushWidget(pushed(), now);
    expect(parsed).toMatchObject({ tasks: 3, waiting: 1, usage: { day: '2026-12-15', weekCostUsd: priced().weekCostUsd } });
    for (const bad of [{ tasks: -1 }, { waiting: 4 }, { tasks: 1.5 }, { version: 2 }, { todayUntil: now - 1 }]) {
      expect(parsePushWidget(pushed(bad), now)).toBeUndefined();
    }
    expect(parsePushWidget([pushed()], now)).toBeUndefined();
  });

  it('keeps the widget field of a sealed message, and ignores one that is not an object', () => {
    const message = (widget: unknown) => utf8Encode(JSON.stringify({
      v: 1, id: 'request:run:req', kind: 'question', hostId: 'h', hostName: 'Mac', workspace: 'w', title: 't', summary: 's',
      sessionId: 'pane', widget, at: '2026-12-15T05:32:00Z',
    }));
    expect(parseAnyPushMessage(message(pushed()))?.widget).toMatchObject({ tasks: 3 });
    expect(parseAnyPushMessage(message('x'))?.widget).toBeUndefined();
    expect(parseAnyPushMessage(message('x'))?.kind).toBe('question');
  });

  it('combines the computers with a fresh reading, and counts only them as connected', () => {
    const one = paired('one');
    const two = paired('two');
    const three = paired('three');
    const reading = (at: number, fields: Partial<WidgetReading> = {}): WidgetReading =>
      ({ pairedAt: one.pairedAt, at, usage: priced(), tasks: 2, waiting: 1, ...fields });
    const snapshot = widgetFromReadings([one, two, three], {
      one: reading(now),
      two: reading(now - 60_000, { tasks: 1, waiting: 0 }),
      // An old reading, and one from an earlier pairing, do not count.
      three: reading(now - 20 * 60_000),
    }, now)!;
    expect(snapshot).toMatchObject({ connected: 2, totalHosts: 3, active: 3, needsAttention: 1, updatedAt: now, cost: 9, tasks: [] });
    expect(snapshot.week).toEqual([2, 4, 6, 8, 10, 12, 9]);
    expect(snapshot.quotas.length).toBe(2);
    expect(widgetFromReadings([one], { one: reading(now, { pairedAt: 'earlier' }) }, now)).toBeNull();
    expect(widgetFromReadings([one], {}, now)).toBeNull();
  });

  it('keeps the reading, and redraws the widget only in the background', async () => {
    const store = memory();
    const readings = createWidgetReadings(store);
    const written: WidgetSnapshot[] = [];
    const write = async (snapshot: WidgetSnapshot) => { written.push(snapshot); };
    const hosts = [paired('one'), paired('two')];
    await followPushWidget(hosts, 'one', pushed(), now, false, hidden, readings, write);
    expect(written).toHaveLength(0);
    expect(Object.keys(await readings.load(['one', 'two'], now))).toEqual(['one']);
    await followPushWidget(hosts, 'two', pushed({ tasks: 0, waiting: 0 }), now, true, hidden, readings, write);
    expect(written).toHaveLength(1);
    expect(written[0]).toMatchObject({ connected: 2, active: 3, needsAttention: 1, cost: 9 });
    // An unknown computer or a malformed summary changes nothing.
    await followPushWidget(hosts, 'gone', pushed(), now, true, hidden, readings, write);
    await followPushWidget(hosts, 'one', { tasks: 1 }, now, true, hidden, readings, write);
    expect(written).toHaveLength(1);
    await readings.forget('one');
    expect(Object.keys(await readings.load(['one', 'two'], now))).toEqual(['two']);
  });

  it('keeps what the open app reads, writing an unchanged reading only every few minutes', async () => {
    const store = memory();
    const save = readingSaver(createWidgetReadings(store));
    const local = { ...host('one'), usage: priced() };
    const found = appReadings(summarize([local, { ...host('off'), state: undefined }], now));
    expect(Object.keys(found)).toEqual(['one']);
    expect(found.one).toMatchObject({ tasks: 3, waiting: 1, at: now });
    const set = jest.spyOn(store, 'setItemAsync');
    await save(found);
    await save({ one: { ...found.one!, at: now + 60_000 } });
    expect(set).toHaveBeenCalledTimes(1);
    await save({ one: { ...found.one!, at: now + 6 * 60_000 } });
    await save({ one: { ...found.one!, tasks: 1, waiting: 0, at: now + 6 * 60_000 + 1 } });
    expect(set).toHaveBeenCalledTimes(3);
  });
});

describe('pushes after a refresh, and out of order (0.8.7 review)', () => {
  it('keeps a newer reading when an older summary of the same computer arrives late', async () => {
    const readings = createWidgetReadings(memory());
    const written: WidgetSnapshot[] = [];
    const write = async (snapshot: WidgetSnapshot) => { written.push(snapshot); };
    const hosts = [paired('one')];
    await followPushWidget(hosts, 'one', pushed({ measuredAt: now, tasks: 0, waiting: 0 }), now, true, hidden, readings, write);
    await followPushWidget(hosts, 'one', pushed({ measuredAt: now - 120_000, tasks: 1, waiting: 0 }), now + 1_000, true, hidden, readings, write);
    expect(written[written.length - 1]!.active).toBe(0);
    expect((await readings.load(['one'], now + 1_000)).one!.tasks).toBe(0);
  });

  it('a push right after the refresh button keeps the computers, cost and task rows the refresh showed', async () => {
    const store = memory();
    const readings = createWidgetReadings(store);
    const hosts = [paired('one'), paired('two')];
    const client = {
      info: async () => ({ protocol: 1, hostId: 'h', hostName: 'Studio', appVersion: '0.8.7', platform: 'mac', capabilities: ['glance'] }),
      state: async () => state(), glance: async () => priced(), bots: jest.fn(), loops: jest.fn(),
    };
    const written: (WidgetSnapshot | null)[] = [];
    const deps = {
      paired: async () => ({ hosts, keys: {}, tokens: { one: 't', two: 't' }, status: {}, clientId: salt }),
      read: (_h: string, use: (c: typeof client, s: AbortSignal) => Promise<unknown>) => use(client, new AbortController().signal),
      showNames: async () => false, write: async (s: WidgetSnapshot | null) => { written.push(s); },
      end: () => undefined, now: () => now, readings,
    } as unknown as RefreshDeps;
    expect(await refreshWidget(deps)).toBe(true);
    const refreshed = written[0]!;
    expect(refreshed.tasks.length).toBeGreaterThan(0);
    const counts = { tasks: refreshed.active, waiting: refreshed.needsAttention };
    await followPushWidget(hosts, 'one', pushed({ ...counts, tasks: counts.tasks / 2, waiting: Math.floor(counts.waiting / 2) }),
      now + 5_000, true, hidden, readings, async (s) => { written.push(s); });
    const after = written[1]!;
    expect(after.connected).toBe(refreshed.connected);
    expect(after.cost).toBe(refreshed.cost);
    expect(after.active).toBe(refreshed.active);
    expect(after.tasks).toEqual(refreshed.tasks);
  });
});


describe('MC-487: a push counts tasks and waits as the open app does', () => {
  interface CountCase {
    name: string;
    workspaces: string[];
    sessions: (Partial<MobileSessionSummary> & { id: string })[];
    bots: unknown[];
    loops: unknown;
    expect: { tasks: number; waiting: number };
  }
  // The computer's `glance::widget_rows` test reads the same cases (native/tauri/src-tauri/src/glance.rs).
  const { cases } = JSON.parse(readFileSync(
    resolve(__dirname, '../../../native/contracts/fixtures/widget-counts-v1.json'), 'utf8')) as { cases: CountCase[] };

  it.each(cases.map((c) => [c.name, c] as const))('%s', (_name, c) => {
    const base = host();
    const counted = {
      ...base,
      state: {
        ...base.state!,
        workspaces: c.workspaces.map((id) => ({ id, name: id, path: '/' + id })),
        sessions: c.sessions.map((s) => pane(s.id, { ...s, terminal: s.kind !== 'claude' })),
      },
      bots: parseBots({ bots: c.bots }),
      loops: parseLoops(c.loops),
    };
    const tasks = hostTasks(counted);
    expect({ tasks: tasks.length, waiting: tasks.filter((t) => t.waiting).length }).toEqual(c.expect);
    // What the open app keeps as this computer's reading for the widget.
    expect(appReadings(summarize([counted], now))[base.id]).toMatchObject(c.expect);
  });
});

describe('MC-567: a push keeps the task list with the app closed', () => {
  const named = { salt, showNames: true };
  const rows = [['s', 'pane-approval', 1], ['s', 'pane-app', 0], ['b', 'pane-new', 0]];
  async function follow(store: ReturnType<typeof memory>, fields: Record<string, unknown>, at: number, names = named, ids = ['one']) {
    const written: WidgetSnapshot[] = [];
    await followPushWidget(ids.map((id) => paired(id)), 'one', pushed({ measuredAt: at, ...fields }), at, true, names,
      createWidgetReadings(store), async (s) => { written.push(s); });
    return written[0]!;
  }
  const open = async (store: ReturnType<typeof memory>, names = named) => {
    const summary = summarize([{ ...host('one'), usage: priced() }], now);
    await readingSaver(createWidgetReadings(store))(appReadings(summary, names));
    return widgetSnapshot(summary, salt, names.showNames, now)!;
  };

  it('lists the tasks a push names, with the links the open app would write', async () => {
    const store = memory();
    const snapshot = await follow(store, { rows }, now, hidden);
    expect(snapshot).toMatchObject({ active: 3, needsAttention: 1 });
    const app = widgetSnapshot(summarize([host('one')], now), salt, false, now)!;
    expect(snapshot.tasks.map((t) => [t.kind, t.waiting, t.title, t.host])).toEqual(
      [['session', true, null, null], ['session', false, null, null], ['bot', false, null, null]]);
    expect(app.tasks.map((t) => t.key)).toEqual(expect.arrayContaining(snapshot.tasks.slice(0, 2).map((t) => t.key)));
  });

  it('takes the names from what the phone read, and only while names are shown', async () => {
    const store = memory();
    const app = await open(store);
    const snapshot = await follow(store, { rows }, now + 1_000);
    const before = new Map(app.tasks.map((t) => [t.key, t]));
    expect(snapshot.tasks[0]).toEqual(before.get(snapshot.tasks[0]!.key));
    expect(snapshot.tasks[0]!.title).toBe('Tests');
    // A task started since is there without a name.
    expect(snapshot.tasks[2]).toMatchObject({ kind: 'bot', title: null, host: 'Studio' });
    const off = await follow(store, { rows }, now + 2_000, hidden);
    expect(off.tasks.every((t) => t.title === null && t.host === null)).toBe(true);
    // Forgotten, not only hidden: the names are not kept once a push found them switched off.
    expect((await createWidgetReadings(store).load(['one'], now)).one!.rows!.every((t) => t.title === null)).toBe(true);
  });

  it('keeps the rows on the widget in their order, a waiting one first', async () => {
    const store = memory();
    const first = await follow(store, { waiting: 0, rows: [['s', 'a', 0], ['s', 'b', 0], ['s', 'c', 0]] }, now);
    const second = await follow(store, { rows: [['s', 'c', 1], ['s', 'd', 0], ['s', 'b', 0]] }, now + 1_000);
    expect(second.tasks.slice(0, 2).map((t) => t.key)).toEqual([first.tasks[2]!.key, first.tasks[1]!.key]);
  });

  it('keeps the last rows for a push that names none, only while its counts match and they are fresh', async () => {
    const store = memory();
    const app = await open(store);
    expect((await follow(store, {}, now + 60_000)).tasks).toEqual(app.tasks);
    // Each push moves the reading on, not the rows' own age.
    expect((await follow(store, {}, now + 14 * 60_000)).tasks).toEqual(app.tasks);
    expect((await follow(store, {}, now + 16 * 60_000)).tasks).toEqual([]);
    await open(store);
    expect((await follow(store, { tasks: 2 }, now + 60_000)).tasks).toEqual([]);
  });

  it('ignores malformed rows and rows that contradict the counts, and still reads the counts', () => {
    for (const bad of [
      'x', [['x', 'a', 0]], [['s', '', 0]], [['s', 'a', 2]], [['s', 'a']], [['constructor', 'a', 0]], ['s'],
      [['s', 'a', 1], ['s', 'b', 1]], [...rows, ['s', 'more', 0]],
    ]) {
      const parsed = parsePushWidget(pushed({ rows: bad }), now)!;
      expect(parsed).toMatchObject({ tasks: 3, waiting: 1 });
      expect(parsed.rows).toBeUndefined();
    }
  });

  it('draws at most five rows of all computers, and drops the old list of names', async () => {
    const store = memory();
    await store.setItemAsync('mightycode.widget.rows.v1', 'names');
    const many = (prefix: string, waits: number) => Array.from({ length: 4 }, (_, i) => ['s', prefix + i, i < waits ? 1 : 0]);
    const readings = createWidgetReadings(store);
    let last: WidgetSnapshot | undefined;
    for (const [id, waits] of [['one', 0], ['two', 2]] as const) {
      await followPushWidget([paired('one'), paired('two')], id, pushed({ tasks: 4, waiting: waits, rows: many(id, waits) }), now, true,
        hidden, readings, async (s) => { last = s; });
    }
    expect(last).toMatchObject({ active: 8, needsAttention: 2 });
    expect(last!.tasks.map((t) => t.waiting)).toEqual([true, true, false, false, false]);
    expect(store.items.has('mightycode.widget.rows.v1')).toBe(false);
  });
});

describe('MC-570: the steps of a push follow on the widget', () => {
  const steps = (rows: unknown) => parsePushWidget(pushed({ rows }), now)?.rows;

  it('reads a row with or without its place in the plan', () => {
    expect(steps([['s', 'a', 1, 4, 6], ['l', 'b', 0]])).toEqual([
      { kind: 'session', id: 'a', waiting: true, step: 4, total: 6 },
      { kind: 'loop', id: 'b', waiting: false },
    ]);
    // A place that makes no sense costs the row its bar, not the row.
    expect(steps([['s', 'a', 1, 7, 6]])).toEqual([{ kind: 'session', id: 'a', waiting: true }]);
  });

  it('keeps them with the reading and moves the bar with the next push', async () => {
    const readings = createWidgetReadings(memory());
    const written: WidgetSnapshot[] = [];
    const write = async (snapshot: WidgetSnapshot) => { written.push(snapshot); };
    const push = (step: number) => pushed({ tasks: 1, waiting: 0, rows: [['s', 'a', 0, step, 6]] });
    await followPushWidget([paired('one')], 'one', push(4), now, true, hidden, readings, write);
    await followPushWidget([paired('one')], 'one', push(5), now, true, hidden, readings, write);
    expect(written.map((snapshot) => snapshot.tasks[0])).toEqual([
      expect.objectContaining({ step: 4, total: 6 }), expect.objectContaining({ step: 5, total: 6 }),
    ]);
  });

  it('keeps the open app\'s steps on the rows only, not a second time in the keychain', () => {
    const one = { ...host('one'), usage: { ...priced(), steps: [['pane-app', 3, 7]] as [string, number, number][] } };
    const kept = appReadings(summarize([one], now), hidden).one!;
    expect(kept.usage).not.toHaveProperty('steps');
    expect(kept.rows!.filter((row) => row.total)).toEqual([expect.objectContaining({ step: 3, total: 7 })]);
  });
});
