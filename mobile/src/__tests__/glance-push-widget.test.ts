import { utf8Encode } from '@/api/relay/crypto';
import {
  appReadings, createWidgetReadings, followPushWidget, parsePushWidget, readingSaver, widgetFromReadings,
  type WidgetReading,
} from '@/lib/glance/push-widget';
import { summarize } from '@/lib/glance/model';
import type { WidgetSnapshot } from '@/lib/glance/widget';
import { parseAnyPushMessage } from '@/lib/push/message';
import { host, now, paired, usage } from './glance-fixtures';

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
