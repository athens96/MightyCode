import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { parseBots } from '@/lib/bots';
import { parseLoops } from '@/lib/loops';
import { hostQuotas, hostTasks, parseGlanceUsage, quotaAge, summarize, taskKey } from '@/lib/glance/model';
import { widgetSettled, widgetShouldWrite, widgetSnapshot, widgetWriter, type WidgetSnapshot } from '@/lib/glance/widget';
import { host, now, pane, salt, state, todayUntil, usage } from './glance-fixtures';

jest.mock('expo', () => ({ requireOptionalNativeModule: () => null }));

describe('activity across paired computers (MC-418)', () => {
  it('matches the approved 2-host example including the hidden model and rows', () => {
    // Read the same inputs as the desktop pet and compare the projection to both native decoders' fixture.
    const fixture = (path: string) => JSON.parse(readFileSync(resolve(__dirname, path), 'utf8'));
    const wire: { now: number; sources: unknown[] } = fixture('../../../native/contracts/fixtures/glance-v1.json');
    const native: WidgetSnapshot = fixture('../../modules/live-progress/tests/fixtures/home-snapshot-v1.json');
    expect(wire.now).toBe(now);
    const first = { ...host(), usage: parseGlanceUsage(wire.sources[0], now) };
    const second = {
      ...host('second'),
      state: { ...state(), sessions: [pane('pane-app'), pane('pane-loop')] },
      usage: parseGlanceUsage(wire.sources[1], now),
    };
    const all = summarize([first, second], now);
    expect(all.tasks).toHaveLength(5);
    expect(all.needsAttention).toBe(1);
    expect(all.tasks[0]?.id).toBe('pane-approval');
    const snapshot = widgetSnapshot(all, salt, false, now);
    expect(snapshot).toMatchObject({
      active: 5, needsAttention: 1, connected: 2, totalHosts: 2, tokens: 128_000, modelCount: 3,
      models: native.models, quotaState: 'shared', todayUntil, cost: native.cost, week: native.week,
      // MC-434: the computers' zone goes with their day end.
      timeZone: 'Asia/Seoul',
    });
    expect(snapshot?.tasks).toHaveLength(5);
    expect(snapshot?.tasks.every((t) => t.kind === 'session')).toBe(true);
    expect(snapshot?.quotas.map((q) => q.usedPercent).sort()).toEqual([72, 86]);
    const offset = now - native.updatedAt;
    expect(snapshot?.quotas).toEqual(native.quotas.map((q) => ({
      ...q, measuredAt: q.measuredAt + offset, resetsAt: q.resetsAt && q.resetsAt + offset,
    })));
    expect(snapshot?.tasks.map((t) => t.waiting)).toEqual(native.tasks.map((t) => t.waiting));
    expect(snapshot?.tasks.every((t) => !t.title && !t.host && t.key.length === 43)).toBe(true);
    const offline = { ...second, state: undefined, usage: undefined };
    const partial = widgetSnapshot(summarize([first, offline], now), salt, false, now);
    expect(partial).toMatchObject({ active: 3, connected: 1, totalHosts: 2, tokens: 100_000, cost: 18.42 });
    // MC-431: an older host sends no cost; its share is unknown, so the widget shows tokens, not a wrong total.
    const older = { ...second, usage: second.usage && { ...second.usage, weekCostUsd: undefined } };
    expect(widgetSnapshot(summarize([first, older], now), salt, false, now)).toMatchObject({ cost: null, week: null });
    for (const bad of [{ weekCostUsd: [1, 2] }, { weekCostUsd: [1, 2, 3, 4, 5, 6, -1] }, { weekCostUsd: 'x' }]) {
      expect(parseGlanceUsage({ ...(wire.sources[0] as object), ...bad }, now)).toBeUndefined();
    }
    const negative = structuredClone(wire.sources[0]) as { models: { costUsd: number }[] };
    negative.models[0]!.costUsd = -1;
    expect(parseGlanceUsage(negative, now)).toBeUndefined();
    expect(widgetSnapshot(summarize([offline], now), salt, false, now)).toMatchObject({
      connected: 0, totalHosts: 1, tokens: null, tasks: [], quotas: [], updatedAt: now,
    });
    expect(widgetSnapshot(summarize([], now), salt, false, now)).toBeNull();
    const empty = { ...host(), state: { ...state(), sessions: [] }, usage: { ...usage(), models: [] } };
    expect(widgetSnapshot(summarize([empty], now), salt, false, now)).toMatchObject({
      connected: 1, active: 0, tokens: 0, quotaState: 'shared',
    });
  });

  it('keeps the oldest waiting task first and counts a loop, bot and pane only once', () => {
    const sessions = [
      pane('p1', { pendingQuestions: 2, pendingPermissions: 3 }),
      pane('p2', { updatedAt: '2026-12-15T05:00:00Z' }),
      pane('p3', { waiting: { agents: 1, commands: 0, others: 0, total: 1 } }),
      pane('private', { workspaceId: 'removed' }), pane('queued', { queued: 2, status: 'idle' }),
      pane('terminal', { kind: 'shell' }), pane('owned', { kind: 'agent-terminal' }), pane('done', { status: 'completed' }),
    ];
    const loops = parseLoops({ enabled: true, loops: [
      { id: 'loop', paneId: 'p1', workspaceId: 'team', state: 'running' },
      { id: 'remote', paneId: 'r1', workspaceId: 'team', state: 'running', readOnly: true },
      { id: 'finished', paneId: 'r2', workspaceId: 'team', state: 'passed' },
      { id: 'paused', paneId: 'r3', workspaceId: 'team', state: 'paused', startedAt: '2026-12-15T05:15:00Z' },
    ] });
    const bots = parseBots({ bots: [
      { id: 'p1', handle: 'first', state: 'working' }, { id: 'p2', handle: 'second', state: 'needsYou' },
      { id: 'sleep', handle: 'zzz', state: 'asleep' }, { id: 'idle', handle: 'idle', state: 'idle', jobs: 3 },
    ] });
    const all = summarize([{ ...host(), state: { ...state(), sessions }, loops, bots }], now);
    expect(all.tasks.map((t) => [t.kind, t.id, t.waiting])).toEqual([
      ['bot', 'p2', true], ['loop', 'paused', true], ['loop', 'loop', true], ['session', 'p3', false],
    ]);
  });

  it('never adds a previous day, incompatible time zones, unsupported hosts or an overflow to today', () => {
    const current = host();
    const other = host('other');
    for (const changed of [undefined, { ...usage(), day: '2026-12-14' }, { ...usage(), timeZone: 'Europe/Paris' },
      { ...usage(), models: [{ provider: 'codex', model: 'a', tokens: Number.MAX_SAFE_INTEGER }] }]) {
      const summary = summarize([current, { ...other, usage: changed }], now);
      expect(summary.counts).toBeUndefined();
      expect(summary.connected).toBe(2);
      expect(summary.tasks).toHaveLength(6);
    }
    const tomorrow = summarize([current], todayUntil);
    expect(tomorrow.counts).toBeUndefined();
    expect(tomorrow.quotas.some((q) => q.usedPercent === 86)).toBe(true);
  });
});

describe('usage and account disclosure', () => {
  it('strictly projects v1 data, drops unshared or invalid quota data and rejects untrusted fields', () => {
    const data = usage();
    expect(parseGlanceUsage({ ...data, email: 'private', hints: ['private'] }, now)).toEqual(data);
    const privateData = { ...data, quotaState: 'private' };
    expect(parseGlanceUsage(privateData, now)?.quotas).toEqual([]);
    const badRows = [
      { group: 'private@example.com' }, { period: 'week' }, { usedPercent: 123 },
      { measuredAt: -1 }, { resetsAt: 'never' }, { usedPercent: NaN },
    ];
    const quotas = badRows.map((change) => ({ ...data.quotas[0], ...change }));
    expect(parseGlanceUsage({ ...data, quotas }, now)?.quotas).toEqual([]);
    for (const part of [{ version: 2 }, { todayUntil: 0 }, { measuredAt: now + 600_000 },
      { day: '2026-02-30' }, { timeZone: 'bad zone' }, { models: null }, { models: data.models.concat(data.models) },
      { models: [{ ...data.models[0], tokens: -1 }] }, { models: [{ ...data.models[0], provider: 'private' }] }]) {
      expect(parseGlanceUsage({ ...data, ...part }, now)).toBeUndefined();
    }
  });

  it('counts an alias it will not show under its provider instead of dropping the computer\'s total', () => {
    const data = usage();
    for (const model of ['/private/path', 'sk-proj-1234567890xyz', '0123456789abcdef00112233',
      'dc5fd7ef-ed94-451b-9276-977c8ff8ea43', 'Basic gpt-4o-mini', 'Bearer gpt-4o-mini']) {
      const models = [...data.models, { provider: 'codex', model, tokens: 1_000 }, { provider: 'codex', model: 'codex', tokens: 500 }];
      const parsed = parseGlanceUsage({ ...data, models }, now);
      expect(parsed?.models).toEqual([...data.models, { provider: 'codex', model: 'codex', tokens: 1_500 }]);
      expect(JSON.stringify(parsed)).not.toContain(model);
    }
  });

  it('treats each quota window independently of the last task refresh', () => {
    const row = usage().quotas[1]!;
    expect(quotaAge(row, now + 15 * 60_000 - 1)).toBe('fresh');
    expect(quotaAge(row, now + 15 * 60_000)).toBe('stale');
    expect(quotaAge(row, now + 60 * 60_000)).toBe('expired');
    const later = now + 60 * 60_000;
    expect(widgetSnapshot(summarize([host()], later), salt, false, later)).toMatchObject({
      quotaState: 'expired', quotas: [], active: 3, tokens: 100_000,
    });
  });

  it('distinguishes observed zero, expired, unavailable and private limits and never averages percentages', () => {
    const original = usage();
    const zero = { ...original.quotas[0]!, usedPercent: 0 };
    const older = { ...zero, measuredAt: now - 100, usedPercent: 52 };
    const ready = { ...original, quotas: [older, zero] };
    expect(hostQuotas(ready)).toEqual([zero]);
    const first = { ...host(), usage: ready };
    const snapshot = widgetSnapshot(summarize([first], now), salt, false, now);
    expect(snapshot?.quotas[0]?.usedPercent).toBe(0);
    expect(widgetSnapshot(summarize([first], now), salt, false, now + 60_000)?.quotaState).toBe('expired');
    const second = { ...host('other'), usage: { ...original, quotas: [older] } };
    expect(widgetSnapshot(summarize([first, second], now), salt, false, now)?.quotas.map((q) => q.usedPercent))
      .toEqual([52, 0]);
    for (const quotaState of ['private', 'unavailable'] as const) {
      const data = { ...host(), usage: { ...ready, quotaState } };
      expect(widgetSnapshot(summarize([data], now), salt, false, now)).toMatchObject({ quotaState, quotas: [] });
    }
  });
});

describe('home screen boundary', () => {
  it('sends opaque keys, never paths, raw identifiers or previews and only user-chosen names after opting in', () => {
    const summary = summarize([host()], now);
    const hidden = widgetSnapshot(summary, salt, false, now)!;
    expect(hidden.tasks.every((t) => t.title === null && t.host === null && /^[\w-]{43}$/.test(t.key))).toBe(true);
    for (const privateWord of ['private', 'Tests', 'Studio', 'pane-', 'computer-local', salt]) {
      expect(JSON.stringify(hidden)).not.toContain(privateWord);
    }
    const shown = widgetSnapshot(summary, salt, true, now)!;
    expect(shown.tasks[0]).toMatchObject({ title: 'Tests', host: 'Studio' });
    // MC-458: an automatically titled pane reads as its request after opting in, its workspace and computer under it.
    expect(shown.tasks[1]).toMatchObject({ title: 'private prompt', host: 'Mighty · Studio' });
    for (const doing of ['/Users/name/file', 'password: hi', 'sk-proj-1234567890xyz', 'see https://example.com', summary.tasks[1]!.id]) {
      expect(widgetSnapshot({ ...summary, tasks: [{ ...summary.tasks[1]!, doing }] }, salt, true, now)?.tasks[0])
        .toMatchObject({ title: 'Mighty', host: 'Studio' });
    }
    const task = summary.tasks[0]!;
    expect(taskKey(salt, task)).not.toBe(taskKey('different', task));
    expect(taskKey(salt, task)).not.toBe(taskKey(salt, { ...task, pairedAt: 'replaced' }));
    for (const widgetTitle of ['/Users/name/file', 'C:\\Users\\name', 'password: hi', 'sk-proj-1234567890xyz',
      task.id, 'dc5fd7ef-ed94-451b-9276-977c8ff8ea43']) {
      expect(widgetSnapshot({ ...summary, tasks: [{ ...task, widgetTitle }] }, salt, true, now)?.tasks[0]?.title).toBeNull();
    }
  });

  it('coalesces heartbeats and serializes redaction behind a slow write, with retry after failure', async () => {
    const data = widgetSnapshot(summarize([host()], now), salt, true, now)!;
    let resolve!: (ok: boolean) => void;
    const pending = new Promise<boolean>((done) => { resolve = done; });
    const setHomeWidget = jest.fn<Promise<boolean>, [string | null]>().mockReturnValueOnce(pending).mockResolvedValue(true);
    const write = widgetWriter({ setHomeWidget });
    const first = write(data);
    await Promise.resolve();
    const later = write({ ...data, updatedAt: now + 2000 });
    const cleared = write(null);
    resolve(true);
    await Promise.all([first, later, cleared]);
    expect(setHomeWidget.mock.calls.map(([json]) => json)).toEqual([JSON.stringify(data), null]);
    await write(data);
    await write({ ...data, updatedAt: now + 30_000 });
    expect(setHomeWidget).toHaveBeenCalledTimes(3);
    setHomeWidget.mockRejectedValueOnce(new Error('storage'));
    await write(null);
    await write(null);
    expect(setHomeWidget).toHaveBeenCalledTimes(5);
    await expect(widgetWriter(null)(data)).resolves.toBeUndefined();
  });
});

describe('widget writes on a cold start', () => {
  it('keeps the last snapshot until a computer answers or every paired one is settled', () => {
    const cold = summarize([{ ...host(), state: undefined, usage: undefined }], now);
    expect(cold.connected).toBe(0);
    expect(widgetSettled(cold, [undefined])).toBe(false);
    expect(widgetSettled(cold, ['checking'])).toBe(false);
    expect(widgetSettled(cold, ['offline', 'unknown'])).toBe(false);
    expect(widgetSettled(cold, ['offline', 'unauthorized'])).toBe(true);
    expect(widgetSettled(summarize([host()], now), ['checking', undefined])).toBe(true);
    expect(widgetSettled(summarize([], now), [])).toBe(true);
  });
});

describe('widget cost after review (MC-431, MC-432)', () => {
  const week = (today: number) => [0, 0, 0, 0, 0, 0, today];
  it('counts a computer with no visible spend as zero and matches today\'s bar to the headline', () => {
    // Each model's cost is rounded on its host and the day's total once: 0.004 + 0.004 is 0.008 but the day says 0.01.
    const spent = { ...host(), usage: { ...usage(), weekCostUsd: week(0.01), models: [
      { provider: 'claude', model: 'sonnet', tokens: 1_000, costUsd: 0.004 },
      { provider: 'claude', model: 'opus', tokens: 1_000, costUsd: 0.004 },
    ] } };
    const idle = { ...host('idle'), usage: { ...usage(), weekCostUsd: week(0), models: [] } };
    const snapshot = widgetSnapshot(summarize([spent, idle], now), salt, false, now);
    expect(snapshot?.cost).toBe(0.01);
    expect(snapshot?.week?.[6]).toBe(0.01);
  });

  it('keeps the kept snapshot while every computer is asleep unless the pairings or the name setting changed', () => {
    const asleep = summarize([{ ...host(), state: undefined, usage: undefined }], now);
    const online = summarize([host()], now);
    const scope = { hosts: ['computer-local'], showNames: false };
    expect(widgetShouldWrite(online, ['online'], scope, null)).toBe(true);
    expect(widgetShouldWrite(asleep, ['checking'], scope, null)).toBe(false);
    expect(widgetShouldWrite(asleep, ['offline'], scope, null)).toBe(false);
    expect(widgetShouldWrite(asleep, ['offline'], scope, scope)).toBe(false);
    expect(widgetShouldWrite(asleep, ['offline'], scope, { ...scope, showNames: true })).toBe(true);
    expect(widgetShouldWrite(asleep, ['offline'], scope, { ...scope, hosts: ['computer-local', 'second'] })).toBe(true);
    expect(widgetShouldWrite(summarize([], now), [], { hosts: [], showNames: false }, scope)).toBe(true);
  });
});

describe('MC-570: a task and its place in the plan', () => {
  it('reads the steps of each pane, and drops only an entry it cannot read', () => {
    const parsed = parseGlanceUsage({
      ...usage(),
      steps: [['pane-app', 3, 7], ['pane-waiting', 0, 2], ['pane-waiting', 3, 2], ['', 1, 2], ['x', 1.5, 2], ['x', 1, 10_000], 'x', ['x']],
    }, now);
    expect(parsed?.steps).toEqual([['pane-app', 3, 7]]);
    for (const steps of [undefined, 'x', []]) expect(parseGlanceUsage({ ...usage(), steps }, now)).toEqual(usage());
  });

  it('gives them to the task of that pane, and to its widget row', () => {
    const one = { ...host(), usage: { ...usage(), steps: [['pane-app', 3, 7], ['gone', 1, 2]] as [string, number, number][] } };
    const tasks = hostTasks(one);
    expect(tasks.find((task) => task.id === 'pane-app')).toMatchObject({ step: 3, total: 7 });
    expect(tasks.filter((task) => task.total)).toHaveLength(1);
    const rows = widgetSnapshot(summarize([one], now), salt, false, now)!.tasks;
    expect(rows.filter((row) => row.total)).toEqual([expect.objectContaining({ step: 3, total: 7, title: null })]);
    expect(rows.filter((row) => !('step' in row))).toHaveLength(2);
  });
});
