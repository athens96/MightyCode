import type { MobileState } from '@/api/types';
import { createGlanceSettings } from '@/lib/glance/settings';
import { hostTasks, summarize, taskKey } from '@/lib/glance/model';
import { currentTask, findWidgetTask, taskPath } from '@/lib/glance/target';
import { withHostClient } from '@/lib/push/host-lease';
import { parseBots } from '@/lib/bots';
import { parseLoops } from '@/lib/loops';
import { useHostsStore } from '@/store/hosts';
import { useLiveStore } from '@/store/live';
import { disconnectGlance, glanceHosts, observeGlance, syncGlanceCapability, useGlanceStore } from '@/store/glance';
import { host, now, paired, pane, salt, state, todayUntil, usage } from './glance-fixtures';

jest.mock('expo-secure-store', () => ({
  getItemAsync: async () => null, setItemAsync: async () => undefined, deleteItemAsync: async () => undefined,
}));
jest.mock('@/lib/push/host-lease', () => ({ withHostClient: jest.fn() }));

const { id, pairedAt } = paired();
function defer<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
}

async function flush() {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
}

function read() {
  return glanceHosts(useHostsStore.getState(), useLiveStore.getState(), {}, {}, useGlanceStore.getState().readings, Date.now());
}

beforeEach(() => {
  jest.spyOn(Date, 'now').mockReturnValue(now);
  useHostsStore.setState({ loaded: true, hosts: [paired()], tokens: { [id]: 'test-device' }, keys: {}, status: {} });
  useLiveStore.setState({ states: { [id]: state() }, capabilities: { [id]: ['bots', 'loops', 'glance'] } });
});

afterEach(() => {
  disconnectGlance(id, true);
  jest.restoreAllMocks();
  jest.mocked(withHostClient).mockReset();
});

describe('state and summary synchronization (MC-418)', () => {
  it('leaves state useful on older builds and requests nothing before the capability is known', () => {
    const glance = jest.fn();
    useLiveStore.setState({ capabilities: {} });
    observeGlance(id, pairedAt, { glance }, state(), true);
    expect(read()[0]).toMatchObject({ state: state() });
    useLiveStore.setState({ capabilities: { [id]: ['bots'] } });
    observeGlance(id, pairedAt, { glance }, state(), false);
    expect(glance).not.toHaveBeenCalled();
    expect(read()[0]).toMatchObject({ unsupported: true });
    expect(summarize(read(), now).tasks).toHaveLength(3);
    expect(summarize(read(), now).counts).toBeUndefined();
  });

  it('uses a late capability announcement once without faking a new state observation or keeping revoked data', async () => {
    const glance = jest.fn().mockResolvedValue(usage());
    useLiveStore.setState({ capabilities: {} });
    observeGlance(id, pairedAt, { glance }, state(), true);
    jest.mocked(Date.now).mockReturnValue(now + 2_000);
    useLiveStore.setState({ capabilities: { [id]: ['glance'] } });
    syncGlanceCapability(id, pairedAt, { glance });
    syncGlanceCapability(id, pairedAt, { glance });
    await flush();
    expect(glance).toHaveBeenCalledTimes(1);
    expect(read()[0]).toMatchObject({ checkedAt: now, usage: usage() });
    useLiveStore.setState({ capabilities: { [id]: [] } });
    syncGlanceCapability(id, pairedAt, { glance });
    expect(useGlanceStore.getState().readings[id]?.usage).toBeUndefined();
    disconnectGlance(id);
    useLiveStore.setState({ capabilities: { [id]: ['glance'] } });
    syncGlanceCapability(id, pairedAt, { glance });
    expect(glance).toHaveBeenCalledTimes(1);
  });

  it('keeps unchanged polls fresh, bounds summary traffic and refreshes promptly on focus', async () => {
    const glance = jest.fn().mockResolvedValue(usage());
    observeGlance(id, pairedAt, { glance }, state(), true);
    await flush();
    expect(read()[0]?.usage).toEqual(usage());
    for (let seconds = 1; seconds < 30; seconds++) {
      jest.mocked(Date.now).mockReturnValue(now + seconds * 1000);
      observeGlance(id, pairedAt, { glance }, state(), false);
    }
    expect(read()[0]?.checkedAt).toBe(now + 29_000);
    expect(glance).toHaveBeenCalledTimes(1);
    jest.mocked(Date.now).mockReturnValue(now + 30_000);
    observeGlance(id, pairedAt, { glance }, state(), false);
    expect(glance).toHaveBeenCalledTimes(2);
    observeGlance(id, pairedAt, { glance }, state(), true);
    expect(glance).toHaveBeenCalledTimes(3);
    await flush();
    jest.mocked(Date.now).mockReturnValue(now + 16 * 60_000);
    expect(read()[0]?.state).toBeUndefined();
  });

  it('keeps confirmed values during a scheduled read, but drops them on failure or at midnight', async () => {
    const refresh = defer<unknown>();
    const midnight = defer<unknown>();
    const glance = jest.fn().mockResolvedValueOnce(usage()).mockReturnValueOnce(refresh.promise)
      .mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(usage()).mockReturnValueOnce(midnight.promise);
    const poll = () => observeGlance(id, pairedAt, { glance }, state(), false);
    poll();
    await flush();
    jest.mocked(Date.now).mockReturnValue(now + 30_000);
    poll();
    expect(read()[0]?.usage).toEqual(usage());
    expect(read()[0]?.checkedAt).toBe(now + 30_000);
    const newer = { ...usage(), measuredAt: now + 30_000, models: [] };
    refresh.resolve(newer);
    await flush();
    expect(read()[0]?.usage).toEqual(newer);
    jest.mocked(Date.now).mockReturnValue(now + 60_000);
    poll();
    expect(read()[0]?.usage).toEqual(newer);
    await flush();
    expect(read()[0]?.usage).toBeUndefined();
    jest.mocked(Date.now).mockReturnValue(todayUntil - 1);
    poll();
    await flush();
    expect(read()[0]?.usage).toEqual(usage());
    jest.mocked(Date.now).mockReturnValue(todayUntil);
    poll();
    expect(read()[0]?.usage).toBeUndefined();
    expect(glance).toHaveBeenCalledTimes(5);
    midnight.resolve(usage()); // Late answer from the previous day.
    await flush();
    expect(read()[0]?.usage).toBeUndefined();
  });

  it('immediately removes revoked limits and rejects a late answer from the old scope', async () => {
    const first = defer<unknown>();
    const second = defer<unknown>();
    const glance = jest.fn().mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    observeGlance(id, pairedAt, { glance }, state(), true);
    expect(summarize(read(), now).tasks).toHaveLength(3);
    const next = { ...state(), glanceRevision: 2, revision: 11 };
    useLiveStore.setState({ states: { [id]: next } });
    observeGlance(id, pairedAt, { glance }, next, false);
    expect(glance.mock.calls[0]![0].aborted).toBe(true);
    expect(read()[0]?.usage).toBeUndefined();
    second.resolve({ ...usage(), quotaState: 'private', quotas: [] });
    await flush();
    first.resolve(usage());
    await flush();
    expect(read()[0]?.usage).toMatchObject({ quotaState: 'private', quotas: [] });
    const removed = { ...next, workspaces: [] };
    useLiveStore.setState({ states: { [id]: removed } });
    expect(read()[0]?.state).toBeUndefined();
    expect(read()[0]?.usage).toBeUndefined();
  });

  it('ignores a previous pairing, handles disconnect, and drops a result after a key is revoked', async () => {
    const late = defer<unknown>();
    const glance = jest.fn().mockReturnValue(late.promise);
    observeGlance(id, 'previous', { glance }, state(), true);
    expect(glance).not.toHaveBeenCalled();
    observeGlance(id, pairedAt, { glance }, state(), true);
    disconnectGlance(id);
    expect(read()[0]).toMatchObject({ checkedAt: now });
    expect(read()[0]?.state).toBeUndefined();
    observeGlance(id, pairedAt, { glance }, state(), true);
    useHostsStore.setState({ tokens: {} });
    late.resolve(usage());
    await flush();
    expect(read()[0]).toEqual({ name: '', id, pairedAt, checkedAt: 0, revoked: true });
    expect(useGlanceStore.getState().readings[id]?.usage).toBeUndefined();
    useHostsStore.setState({ hosts: [] });
    expect(read()).toEqual([]);
  });

  it('only consumes successful bot and loop results matching the current state revision', async () => {
    const glance = jest.fn().mockRejectedValue(new Error('no summary'));
    observeGlance(id, pairedAt, { glance }, state(), true);
    await flush();
    const bots = parseBots({ bots: [{ id: 'b', handle: 'one', state: 'working' }] });
    const loops = parseLoops({ enabled: true, loops: [{ id: 'l', paneId: 'p', workspaceId: 'team', state: 'paused' }] });
    const observations = useGlanceStore.getState().readings;
    const query = (revision: number, error?: string) => glanceHosts(
      useHostsStore.getState(), useLiveStore.getState(),
      { [id]: { data: bots, revision, error, loading: false, unsupported: false } },
      { [id]: { data: loops, revision, error, loading: false, unsupported: false } }, observations, now);
    expect(query(1)[0]?.tasksReady).toBe(true);
    expect(query(2)[0]?.tasksReady).toBe(false);
    expect(summarize(query(1), now).tasks).toHaveLength(5);
    expect(summarize(query(2), now).tasks).toHaveLength(3);
    expect(summarize(query(1, 'denied'), now).tasks).toHaveLength(3);
  });
});

describe('widget links', () => {
  const task = hostTasks(host())[0]!;
  function client(data: MobileState) {
    return {
      info: jest.fn().mockResolvedValue({ capabilities: ['bots', 'loops'] }),
      state: jest.fn().mockResolvedValue(data),
      bots: jest.fn().mockResolvedValue({ bots: [{ id: 'b', handle: 'one', state: 'working' }] }),
      loops: jest.fn().mockResolvedValue({ enabled: true, loops: [
        { id: 'l', paneId: 'p', workspaceId: 'team', state: 'running' },
      ] }),
    };
  }
  it('resolves only opaque keys and verifies authorized sessions, bots and loops on the source computer', async () => {
    const key = taskKey(salt, task);
    expect(findWidgetTask(key, salt, [task])).toEqual(task);
    for (const invalid of [task.id, key + '?action=approve', 'https://example.invalid', '../session']) {
      expect(findWidgetTask(invalid, salt, [task])).toBeUndefined();
    }
    expect(findWidgetTask(key, salt, [{ ...task, pairedAt: 'new' }])).toBeUndefined();
    const signal = new AbortController().signal;
    const active = client(state());
    await expect(currentTask(active, task, signal)).resolves.toBe(true);
    await expect(currentTask(active, { ...task, kind: 'bot', id: 'b' }, signal)).resolves.toBe(true);
    await expect(currentTask(active, { ...task, kind: 'loop', id: 'l' }, signal)).resolves.toBe(true);
    const stopped = client({ ...state(), sessions: [pane(task.id, { status: 'completed' })] });
    await expect(currentTask(stopped, task, signal)).resolves.toBe(false);
    await expect(currentTask(client({ ...state(), workspaces: [] }), task, signal)).resolves.toBe(false);
    const older = client(state());
    older.info.mockResolvedValue({ protocol: 1 });
    await expect(currentTask(older, { ...task, kind: 'bot', id: 'b' }, signal)).resolves.toBe(false);
    expect(older.bots).not.toHaveBeenCalled();
  });

  it.each(['bot', 'loop'] as const)('rejects changes to the %s or its sharing scope during verification', async (kind) => {
    const resource = { ...task, kind, id: kind === 'bot' ? 'b' : 'l' };
    const signal = new AbortController().signal;
    const revision = kind === 'bot' ? 'botsRevision' : 'loopsRevision';
    const before = state();
    for (const changed of [{ [revision]: 2 }, { glanceRevision: 2 }, { workspaces: [] }, { revision: 1 }]) {
      const source = client({ ...before, revision: 11, ...changed });
      source.state.mockResolvedValueOnce(before);
      await expect(currentTask(source, resource, signal)).resolves.toBe(false);
      expect(source.state).toHaveBeenCalledTimes(2);
    }
    const unrelated = client({ ...before, revision: 11 });
    unrelated.state.mockResolvedValueOnce(before);
    await expect(currentTask(unrelated, resource, signal)).resolves.toBe(true);
    const older = { ...before, [revision]: undefined };
    const legacy = client({ ...older, revision: 11 });
    legacy.state.mockResolvedValueOnce(older);
    await expect(currentTask(legacy, resource, signal)).resolves.toBe(false);
  });

  it('checks the pairing again after the read and rejects traversal and removed hosts', async () => {
    const pending = defer<boolean>();
    jest.mocked(withHostClient).mockReturnValueOnce(pending.promise);
    const opening = taskPath(task);
    useHostsStore.setState({ hosts: [paired('other')] });
    pending.resolve(true);
    await expect(opening).resolves.toBeUndefined();
    useHostsStore.setState({ hosts: [paired()] });
    for (const invalid of ['..', '../escaped', '%2e%2e', 'a\\b', 'a?x=y', '']) {
      await expect(taskPath({ ...task, id: invalid })).resolves.toBeUndefined();
    }
    await expect(taskPath({ ...task, kind: 'loop', id: 'create' })).resolves.toBeUndefined();
    expect(withHostClient).toHaveBeenCalledTimes(1);
    jest.mocked(withHostClient).mockResolvedValueOnce(true);
    await expect(taskPath(task)).resolves.toBe('/host/computer-local/session/pane-approval');
  });
});

describe('widget privacy preference', () => {
  it('defaults to hidden and an explicit hide wins over a late load or an earlier pending enable', async () => {
    const read = defer<string>();
    const save = jest.fn().mockResolvedValue(undefined);
    const remove = jest.fn().mockResolvedValue(undefined);
    const pref = createGlanceSettings({
      getItemAsync: () => read.promise, setItemAsync: save, deleteItemAsync: remove,
    });
    expect(pref.get()).toBe(false);
    const enable = pref.setShowNames(true);
    const hide = pref.setShowNames(false);
    read.resolve('yes');
    await Promise.all([enable, hide]);
    expect(pref.get()).toBe(false);
    expect(save.mock.calls.map((args) => args[1])).toEqual(['yes', 'no']);
    await pref.setShowNames(true);
    expect(pref.get()).toBe(true);
    save.mockRejectedValueOnce(new Error('write failed'));
    await pref.setShowNames(false);
    expect(remove).toHaveBeenCalledTimes(1);
    expect(pref.get()).toBe(false);
    await pref.setShowNames(true);
    save.mockRejectedValueOnce(new Error('write failed'));
    remove.mockRejectedValueOnce(new Error('delete failed'));
    await expect(pref.setShowNames(false)).rejects.toThrow();
    expect(pref.get()).toBe(false);
  });
});

describe('widget titles', () => {
  it('never names a delegated child by its fixed title, which is its task text, only by its workspace (MC-430)', () => {
    const base = host();
    const child = pane('pane-child', { title: 'Review my proposed salary raise', titleMode: 'fixed', parentSessionId: 'pane-app' });
    const tasks = hostTasks({ ...base, state: { ...base.state!, sessions: [...base.state!.sessions, child] } });
    expect(tasks.find((t) => t.id === 'pane-child')?.widgetTitle).toBe('Mighty');
    expect(tasks.find((t) => t.id === 'pane-approval')?.widgetTitle).toBe('Tests');
  });

  it('never names a usage-limit continuation or a loop by the goal its fixed title carries, only by its workspace', () => {
    const base = host();
    const continued = pane('pane-next', {
      title: 'Review my proposed salary raise (Codex)', titleMode: 'fixed',
      continuedFrom: { paneId: 'pane-app', title: 'Review my proposed salary raise' },
    });
    const looping = pane('pane-loop', { title: 'Loop · Fix the salary sheet', titleMode: 'fixed' });
    const loops = parseLoops({ enabled: true, loops: [{ id: 'l', paneId: 'pane-loop', workspaceId: 'team', state: 'running' }] });
    const tasks = hostTasks({ ...base, loops, state: { ...base.state!, sessions: [...base.state!.sessions, continued, looping] } });
    expect(tasks.find((t) => t.id === 'pane-next')?.widgetTitle).toBe('Mighty');
    const loopRow = tasks.find((t) => t.kind === 'loop');
    expect(loopRow?.id).toBe('l');
    expect(loopRow?.widgetTitle).toBe('Mighty');
    expect(JSON.stringify(tasks.map((t) => t.widgetTitle))).not.toContain('salary');
  });
});
