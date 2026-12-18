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
import type { WidgetSnapshot } from '@/lib/glance/widget';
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
    await followPushWidget(hosts, 'one', pushed(), now, false, readings, write);
    expect(written).toHaveLength(0);
    expect(Object.keys(await readings.load(['one', 'two'], now))).toEqual(['one']);
    await followPushWidget(hosts, 'two', pushed({ tasks: 0, waiting: 0 }), now, true, readings, write);
    expect(written).toHaveLength(1);
    expect(written[0]).toMatchObject({ connected: 2, active: 3, needsAttention: 1, cost: 9 });
    // An unknown computer or a malformed summary changes nothing.
    await followPushWidget(hosts, 'gone', pushed(), now, true, readings, write);
    await followPushWidget(hosts, 'one', { tasks: 1 }, now, true, readings, write);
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
    await followPushWidget(hosts, 'one', pushed({ measuredAt: now, tasks: 0, waiting: 0 }), now, true, readings, write);
    await followPushWidget(hosts, 'one', pushed({ measuredAt: now - 120_000, tasks: 1, waiting: 0 }), now + 1_000, true, readings, write);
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
      now + 5_000, true, readings, async (s) => { written.push(s); });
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
  // The computer's `glance::widget_counts` test reads the same cases (native/tauri/src-tauri/src/glance.rs).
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
