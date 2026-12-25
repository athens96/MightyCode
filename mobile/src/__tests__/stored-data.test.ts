import { AppState } from 'react-native';
import type { MobileBots, MobileLoops, MobileSessionDetail, MobileSessionSummary, MobileState } from '@/api/types';
import { parseBots } from '@/lib/bots';
import { parseLoops } from '@/lib/loops';
import { workspaceMute } from '@/lib/push/workspace-mute';
import {
  MAX_STORED_AGE_MS,
  MAX_STORED_CHARS,
  MAX_STORED_DETAILS,
  STORED_REFRESH_MS,
  STORED_VERSION,
  STORED_WRITE_MS,
  createStoredData,
  type StoredFiles,
} from '@/lib/stored-data';
import { useBotsStore } from '@/store/bots';
import { useHostsStore, type PairedHost } from '@/store/hosts';
import { heldSessionDetail, useLiveStore } from '@/store/live';
import { useLoopsStore } from '@/store/loops';
import { storedDetailKey, useStoredStore } from '@/store/stored';
import { forgetStoredDetail, loadStoredDetail, startStoredData } from '@/store/stored-data';

jest.mock('expo-secure-store', () => ({
  getItemAsync: jest.fn(async () => null),
  setItemAsync: jest.fn(async () => undefined),
  deleteItemAsync: jest.fn(async () => undefined),
}));

jest.mock('@/lib/push/workspace-mute', () => ({
  workspaceMute: { learn: jest.fn(async () => undefined), forget: jest.fn(async () => undefined), resume: jest.fn() },
}));

const HOST = 'mac';
const PANE = 'pane:1/a';
const START = Date.parse('2026-12-25T03:00:00Z');

/** The phone's file system, in memory. */
function memoryFiles() {
  const disk = new Map<string, Map<string, { text: string; modifiedAt: number }>>();
  let writes = 0;
  const files: StoredFiles = {
    hosts: () => [...disk.keys()],
    list: (hostId) => [...(disk.get(hostId) ?? [])].map(([name, file]) => ({ name, modifiedAt: file.modifiedAt })),
    read: async (hostId, name) => disk.get(hostId)?.get(name)?.text ?? null,
    write: (hostId, name, text) => {
      writes += 1;
      const host = disk.get(hostId) ?? new Map<string, { text: string; modifiedAt: number }>();
      disk.set(hostId, host.set(name, { text, modifiedAt: Date.now() }));
    },
    remove: (hostId, name) => void disk.get(hostId)?.delete(name),
    removeHost: (hostId) => void disk.delete(hostId),
  };
  return {
    files,
    disk,
    writes: () => writes,
    names: (hostId = HOST) => [...(disk.get(hostId)?.keys() ?? [])].sort(),
    everything: () => [...disk.values()].flatMap((host) => [...host.values()].map((file) => file.text)).join('\n'),
  };
}

const session = (over: Partial<MobileSessionSummary> = {}): MobileSessionSummary => ({
  id: PANE,
  workspaceId: 'w1',
  title: 'Fix the login',
  kind: 'claude',
  provider: 'claude',
  model: 'opus',
  status: 'running',
  revision: 9,
  terminal: false,
  pendingPermissions: 0,
  pendingQuestions: 0,
  queued: 0,
  updatedAt: '2026-12-25T02:59:00Z',
  ...over,
});

const state = (revision: number, over: Partial<MobileState> = {}): MobileState => ({
  protocol: 1,
  revision,
  hostName: 'Studio Mac',
  workspaces: [{ id: 'w1', name: 'App', path: '/app' }],
  sessions: [session()],
  ...over,
});

const detail = (revision: number, over: Partial<MobileSessionDetail> = {}): MobileSessionDetail => ({
  protocol: 1,
  revision,
  session: session(),
  entries: [{ id: 'e1', kind: 'assistant', text: 'Working on it', timestamp: '2026-12-25T02:59:00Z', provider: 'claude' }],
  permissions: [],
  queued: [{ id: 'q1', text: 'then the tests' }],
  ...over,
});

const bots = (): MobileBots =>
  parseBots({
    protocol: 1,
    bots: [{ id: 'b1', handle: 'kong', name: 'Kong', state: 'idle', home: { recent: [], metrics: [], onceDraft: { id: 'd1', summary: 'DRAFT-SECRET' } } }],
    reports: [{ id: 'r1', botId: 'b1', handle: 'kong', at: '2026-12-25T01:00:00Z', status: 'ok', summary: 'All good', read: false }],
    approvals: [{ id: 'a1', botId: 'b1', handle: 'kong', text: 'APPROVAL-SECRET' }],
  });

const loops = (): MobileLoops =>
  parseLoops({
    protocol: 1,
    enabled: true,
    loops: [{ id: 'l1', title: 'Make it green', state: 'running', startedAt: '2026-12-25T02:00:00Z', criteria: [], iterations: [] }],
  });

const host = (over: Partial<PairedHost> = {}): PairedHost => ({
  id: HOST,
  name: 'Mac',
  serverId: 's',
  relayUrl: 'wss://relay.test',
  hostPublicKeyB64: 'PUBLIC-KEY',
  hostId: 'h',
  appVersion: '0.8.12',
  pairedAt: '2026-12-01T00:00:00Z',
  ...over,
});

/** Lets the reads of an in-memory file settle. */
async function settle(): Promise<void> {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
}

function expectNothingStored(): void {
  const { state: states, details, bots: allBots, loops: allLoops, info } = useStoredStore.getState();
  expect([states, details, allBots, allLoops, info]).toEqual([{}, {}, {}, {}, {}]);
}

function resetStores(): void {
  useLiveStore.setState({ states: {}, details: {}, detailReceivedAt: {}, capabilities: {}, hostIdentity: {}, commands: {} });
  useBotsStore.setState({ hosts: {} });
  useLoopsStore.setState({ hosts: {} });
  useStoredStore.setState({ info: {}, state: {}, bots: {}, loops: {}, details: {} });
}

beforeEach(() => {
  jest.useFakeTimers({ now: START });
  jest.mocked(workspaceMute.learn).mockClear();
  resetStores();
});
afterEach(() => jest.useRealTimers());

describe('the files (MC-545)', () => {
  it('reads back what was written, with when it was received', async () => {
    const { files } = memoryFiles();
    const data = createStoredData({ files });
    data.saveList(HOST, 'state', state(5), START - 1000);
    data.saveList(HOST, 'info', { capabilities: ['mighty', 'files'], identity: { platform: 'macos', appVersion: '0.8.12' } }, START);
    data.saveList(HOST, 'loops', loops(), START);
    data.saveList(HOST, 'bots', bots(), START);
    data.saveDetail(HOST, PANE, detail(12), START);
    data.flush();

    const next = createStoredData({ files });
    expect(await next.readList(HOST, 'state')).toEqual({ data: state(5), receivedAt: START - 1000 });
    expect((await next.readList(HOST, 'info'))?.data).toEqual({
      capabilities: ['mighty', 'files'],
      identity: { platform: 'macos', appVersion: '0.8.12' },
    });
    expect((await next.readList(HOST, 'loops'))?.data).toEqual(loops());
    const read = (await next.readList(HOST, 'bots'))!.data;
    expect(read.reports).toEqual(bots().reports);
    expect(read.bots.map((bot) => bot.handle)).toEqual(['kong']);
    expect((await next.readDetail(HOST, PANE))?.data).toEqual(detail(12));
  });

  it('stores no request waiting for an answer, no count of one, no setting and no mark of the entries', async () => {
    const { files, everything } = memoryFiles();
    const data = createStoredData({ files });
    const asked = session({ pendingPermissions: 2, pendingQuestions: 1, childState: 'waiting', attention: 'ATTENTION-SECRET' } as never);
    data.saveList(HOST, 'state', state(5, { sessions: [asked] }), START);
    data.saveList(HOST, 'bots', bots(), START);
    data.saveDetail(
      HOST,
      PANE,
      {
        ...detail(12),
        session: asked,
        body: 'BODY-MARK',
        permissions: [{ id: 'p1', title: 'PERMISSION-SECRET' }],
        settings: { editable: true, model: 'SETTINGS-SECRET' },
        mighty: { style: 'cli', runs: [], panel: { title: 'PANEL-SECRET' }, ouroboros: { title: 'PANEL-SECRET' } },
      } as never,
      START,
    );
    data.flush();
    expect(everything()).not.toMatch(/SECRET|BODY-MARK/);
    const kept = (await data.readDetail(HOST, PANE))!.data;
    expect(kept.permissions).toEqual([]);
    expect(kept.session).toMatchObject({ pendingPermissions: 0, pendingQuestions: 0 });
    expect(kept.session.childState).toBeUndefined();
    expect((await data.readList(HOST, 'state'))!.data.sessions[0]).toMatchObject({ pendingPermissions: 0, pendingQuestions: 0 });
    expect((await data.readList(HOST, 'bots'))!.data.approvals).toEqual([]);
  });

  it('stops the clocks of work that had not ended', async () => {
    const { files } = memoryFiles();
    const data = createStoredData({ files });
    const rows = [
      { index: 0, text: 'done', state: 'done', startedAt: 1, endedAt: 2 },
      { index: 1, text: 'now', state: 'current', startedAt: 3 },
    ];
    const run = { id: 'r1', status: 'running', input: 'go', blocks: [], progress: { title: 'P', rows } };
    data.saveDetail(HOST, PANE, detail(12, { mighty: { style: 'cli', runs: [run] } as never }), START);
    data.flush();
    const kept = (await data.readDetail(HOST, PANE))!.data.mighty!.runs[0]!.progress!.rows;
    expect(kept[0]).toMatchObject({ startedAt: 1, endedAt: 2 });
    expect(kept[1]).not.toHaveProperty('startedAt');
  });

  it.each([
    ['unreadable', (_: string) => '{"version":1,'],
    ['of another version', (text: string) => text.replace(`"version":${STORED_VERSION}`, `"version":${STORED_VERSION + 1}`)],
    ['of another computer', (text: string) => text.replace(`"hostId":"${HOST}"`, '"hostId":"other"')],
    ['of another shape', (text: string) => text.replace('"sessions":[', '"panes":[')],
  ])('ignores and deletes a file that is %s', async (_, spoil) => {
    const { files, disk, names } = memoryFiles();
    const data = createStoredData({ files });
    data.saveList(HOST, 'state', state(5), START);
    data.flush();
    const file = disk.get(HOST)!.get('state.json')!;
    const spoiled = spoil(file.text);
    expect(spoiled).not.toBe(file.text);
    file.text = spoiled;
    expect(await createStoredData({ files }).readList(HOST, 'state')).toBeUndefined();
    expect(names()).toEqual([]);
  });

  it('drops data older than the limit when read, and its file when swept', async () => {
    const { files, names } = memoryFiles();
    const data = createStoredData({ files });
    data.saveList(HOST, 'state', state(5), START);
    data.saveList(HOST, 'loops', loops(), START);
    data.flush();
    jest.setSystemTime(START + MAX_STORED_AGE_MS);
    expect(await data.readList(HOST, 'state')).toBeDefined();
    jest.setSystemTime(START + MAX_STORED_AGE_MS + 1);
    expect(await data.readList(HOST, 'state')).toBeUndefined();
    expect(names()).toEqual(['loops.json']);
    data.sweep([HOST]);
    expect(names()).toEqual([]);
  });

  it('keeps the conversations updated last, up to the limit', async () => {
    const { files, names } = memoryFiles();
    const data = createStoredData({ files });
    for (let i = 0; i < MAX_STORED_DETAILS + 3; i += 1) {
      jest.setSystemTime(START + i * 1000);
      data.saveDetail(HOST, `p${i}`, detail(1), Date.now());
      data.flush();
    }
    expect(names()).toHaveLength(MAX_STORED_DETAILS);
    expect(names()).not.toContain('detail-p2.json');
    expect(names()).toContain('detail-p3.json');
  });

  it('keeps the conversation just written when the clock was set back', async () => {
    const { files, names } = memoryFiles();
    const data = createStoredData({ files });
    for (let i = 0; i < MAX_STORED_DETAILS; i += 1) {
      jest.setSystemTime(START + i * 1000);
      data.saveDetail(HOST, `p${i}`, detail(1), Date.now());
      data.flush();
    }
    jest.setSystemTime(START - 3_600_000);
    data.saveDetail(HOST, 'late', detail(1), Date.now());
    data.flush();
    expect(names()).toHaveLength(MAX_STORED_DETAILS);
    expect(names()).toContain('detail-late.json');
    expect(names()).not.toContain('detail-p0.json');
  });

  it('keeps the way back to the chat of a one-time request, and gives none where the host gave none', async () => {
    const { files } = memoryFiles();
    const data = createStoredData({ files });
    const card = { status: 'watching', place: 'site', what: 'watch', untilWords: 'x', question: 'Which one?' };
    const live = parseBots({
      bots: [
        {
          id: 'b1',
          handle: 'kong',
          name: 'Kong',
          state: 'idle',
          home: {
            recent: [],
            metrics: [],
            once: [
              { ...card, key: 'k1', pane: 'pane-7', chatAlive: true },
              { ...card, key: 'k2', pane: 'pane-8', chatAlive: false },
            ],
          },
        },
      ],
    });
    data.saveList(HOST, 'bots', live, Date.now());
    data.flush();
    const back = (await data.readList(HOST, 'bots'))!.data as MobileBots;
    expect(back.bots[0]!.home!.once).toEqual(live.bots[0]!.home!.once);
    expect(back.bots[0]!.home!.once!.map((item) => item.pane)).toEqual(['pane-7', undefined]);
  });

  it('cuts a long conversation to its newest part, and keeps a file inside its size', async () => {
    const { files, disk } = memoryFiles();
    const data = createStoredData({ files });
    const entries = Array.from({ length: 60 }, (_, i) => ({ ...detail(1).entries[0]!, id: `e${i}`, text: 'x'.repeat(20_000) }));
    const runs = Array.from({ length: 60 }, (_, i) => ({ id: `r${i}`, status: 'completed', input: 'y'.repeat(20_000), blocks: [] }));
    data.saveDetail(HOST, PANE, detail(1, { entries, mighty: { style: 'cli', runs } as never }), START);
    data.flush();
    const [file] = [...disk.get(HOST)!.values()];
    expect(file!.text.length).toBeLessThan(MAX_STORED_CHARS + 1000);
    const kept = (await data.readDetail(HOST, PANE))!.data;
    expect(kept.entries.at(-1)!.id).toBe('e59');
    expect(kept.entries.length).toBeLessThan(60);
    expect(kept.mighty!.runs.at(-1)!.id).toBe('r59');
  });

  it('writes a moving record at most once in the wait, and an unchanged one not at all', () => {
    const { files, writes, disk } = memoryFiles();
    const data = createStoredData({ files });
    for (let revision = 1; revision <= 10; revision += 1) data.saveList(HOST, 'state', state(revision), START);
    expect(writes()).toBe(0);
    jest.advanceTimersByTime(STORED_WRITE_MS);
    expect(writes()).toBe(1);
    expect(disk.get(HOST)!.get('state.json')!.text).toContain('"revision":10');
    data.saveList(HOST, 'state', state(10), Date.now());
    data.saveDetail(HOST, PANE, detail(3), Date.now());
    jest.advanceTimersByTime(STORED_WRITE_MS);
    expect(writes()).toBe(2);
    data.saveDetail(HOST, PANE, detail(3), Date.now());
    jest.advanceTimersByTime(STORED_WRITE_MS);
    expect(writes()).toBe(2);
    // Its time is still brought up to date now and then.
    jest.advanceTimersByTime(STORED_REFRESH_MS);
    data.saveList(HOST, 'state', state(10), Date.now());
    jest.advanceTimersByTime(STORED_WRITE_MS);
    expect(writes()).toBe(3);
  });

  it('gives nothing back for a computer removed while its file was read', async () => {
    const { files } = memoryFiles();
    const data = createStoredData({ files });
    data.saveList(HOST, 'state', state(5), START);
    data.flush();
    const reading = data.readList(HOST, 'state');
    data.removeHost(HOST);
    expect(await reading).toBeUndefined();
  });

  it('goes on without a file system', async () => {
    const broken = (): never => {
      throw new Error('no file system');
    };
    const data = createStoredData({ files: { hosts: broken, list: broken, read: broken, write: broken, remove: broken, removeHost: broken } });
    data.saveList(HOST, 'state', state(5), START);
    expect(() => {
      jest.advanceTimersByTime(STORED_WRITE_MS);
      data.sweep([]);
      data.removeHost(HOST);
    }).not.toThrow();
    expect(await data.readList(HOST, 'state')).toBeUndefined();
  });
});

describe('the app with stored data (MC-545)', () => {
  let stop: (() => void) | undefined;
  afterEach(() => {
    stop?.();
    stop = undefined;
  });

  function pair(...hosts: PairedHost[]): void {
    useHostsStore.setState({ hosts, keys: {}, tokens: Object.fromEntries(hosts.map(({ id }) => [id, `TOKEN-${id}`])), loaded: true });
  }

  /** The files an earlier run left. */
  function earlier() {
    const memory = memoryFiles();
    const data = createStoredData({ files: memory.files });
    data.saveList(HOST, 'state', state(50), START - 60_000);
    data.saveList(HOST, 'info', { capabilities: ['mighty'] }, START - 60_000);
    data.saveList(HOST, 'bots', bots(), START - 60_000);
    data.saveList(HOST, 'loops', loops(), START - 60_000);
    data.saveDetail(HOST, PANE, detail(90), START - 60_000);
    data.flush();
    return memory;
  }

  it('shows everything stored after a cold start, only once the pairings are read', async () => {
    const { files } = earlier();
    useHostsStore.setState({ hosts: [], keys: {}, tokens: {}, loaded: false });
    stop = startStoredData(files);
    await settle();
    expect(useStoredStore.getState().state).toEqual({});
    pair(host());
    await settle();
    const stored = useStoredStore.getState();
    expect(stored.state[HOST]).toMatchObject({ receivedAt: START - 60_000, data: { hostName: 'Studio Mac' } });
    expect(stored.info[HOST]!.data.capabilities).toEqual(['mighty']);
    expect(stored.bots[HOST]!.data.bots).toHaveLength(1);
    expect(stored.loops[HOST]!.data.loops).toHaveLength(1);
    // A conversation is read when it is opened.
    expect(stored.details).toEqual({});
    await loadStoredDetail(HOST, PANE);
    expect(useStoredStore.getState().details[storedDetailKey(HOST, PANE)]!.data.entries).toHaveLength(1);
  });

  it('keeps stored data out of the live stores: no delta base, nothing learned for notifications', async () => {
    const { files } = earlier();
    pair(host());
    stop = startStoredData(files);
    await settle();
    await loadStoredDetail(HOST, PANE);
    expect(useStoredStore.getState().details[storedDetailKey(HOST, PANE)]).toBeDefined();
    expect(heldSessionDetail(HOST, PANE)).toBeUndefined();
    const { states, details, capabilities } = useLiveStore.getState();
    expect({ states, details, capabilities }).toEqual({ states: {}, details: {}, capabilities: {} });
    expect(useBotsStore.getState().hosts).toEqual({});
    expect(useLoopsStore.getState().hosts).toEqual({});
    expect(workspaceMute.learn).not.toHaveBeenCalled();
  });

  it('lets the first live answer replace the stored one, also with a lower revision', async () => {
    const { files, disk } = earlier();
    pair(host());
    stop = startStoredData(files);
    await settle();
    await loadStoredDetail(HOST, PANE);
    // The desktop app started again: its revisions begin anew.
    useLiveStore.getState().applyState(HOST, state(2, { hostName: 'Renamed Mac' }));
    useLiveStore.getState().applyDetail(HOST, PANE, detail(3));
    useBotsStore.getState().apply(HOST, bots(), 1);
    useLoopsStore.getState().apply(HOST, loops(), 1);
    useLiveStore.getState().setCapabilities(HOST, ['files']);
    expect(useLiveStore.getState().states[HOST]).toMatchObject({ revision: 2, hostName: 'Renamed Mac' });
    expect(heldSessionDetail(HOST, PANE)!.revision).toBe(3);
    expectNothingStored();
    jest.advanceTimersByTime(STORED_WRITE_MS);
    expect(disk.get(HOST)!.get('state.json')!.text).toContain('"revision":2');
  });

  it('does not put a stored record over a live one that came while the file was read', async () => {
    const { files } = earlier();
    const reads: (() => void)[] = [];
    const slow: StoredFiles = {
      ...files,
      read: async (hostId, name) => {
        const text = await files.read(hostId, name);
        await new Promise<void>((resolve) => reads.push(resolve));
        return text;
      },
    };
    pair(host());
    // With the write not waiting any more, only the check after the read stands between the two.
    stop = startStoredData(slow);
    const opening = loadStoredDetail(HOST, PANE);
    await settle();
    useLiveStore.getState().applyState(HOST, state(2));
    useLiveStore.getState().applyDetail(HOST, PANE, detail(3));
    jest.advanceTimersByTime(STORED_WRITE_MS);
    while (reads.length > 0) {
      reads.splice(0).forEach((resolve) => resolve());
      await settle();
    }
    await opening;
    expect(useStoredStore.getState().state).toEqual({});
    expect(useStoredStore.getState().details).toEqual({});
    expect(useStoredStore.getState().loops[HOST]).toBeDefined();
  });

  it('leaves no file of a computer removed while a write waited, nor of a late answer from it', async () => {
    const { files, disk } = memoryFiles();
    pair(host());
    stop = startStoredData(files);
    useLiveStore.getState().applyState(HOST, state(1));
    jest.advanceTimersByTime(STORED_WRITE_MS);
    expect(disk.has(HOST)).toBe(true);
    useLiveStore.getState().applyState(HOST, state(2));
    useLiveStore.getState().applyDetail(HOST, PANE, detail(2));
    const removing = useHostsStore.getState().removeHost(HOST);
    await settle();
    useLiveStore.getState().applyState(HOST, state(3));
    jest.advanceTimersByTime(STORED_WRITE_MS * 2);
    await removing;
    await settle();
    useLiveStore.getState().applyState(HOST, state(4));
    jest.advanceTimersByTime(STORED_WRITE_MS * 2);
    expect(disk.has(HOST)).toBe(false);
    expect(useStoredStore.getState().state).toEqual({});
  });

  it('deletes the files when the computer refuses the phone', async () => {
    const { files, disk } = earlier();
    pair(host());
    stop = startStoredData(files);
    await settle();
    useLiveStore.getState().applyState(HOST, state(2));
    const refusing = useHostsStore.getState().forgetSecrets(HOST, 'refused');
    // An answer that was under way, taken while the secret is still being deleted.
    useLiveStore.getState().applyDetail(HOST, PANE, detail(3));
    await settle();
    await refusing;
    useLiveStore.getState().applyState(HOST, state(3));
    jest.advanceTimersByTime(STORED_WRITE_MS * 2);
    expect(disk.has(HOST)).toBe(false);
    expectNothingStored();
  });

  it('keeps the data again once the computer is paired anew', async () => {
    const { files, disk } = memoryFiles();
    pair(host());
    stop = startStoredData(files);
    const removing = useHostsStore.getState().removeHost(HOST);
    await settle();
    await removing;
    pair(host({ pairedAt: '2026-12-25T03:00:00Z' }));
    useLiveStore.getState().applyState(HOST, state(1));
    jest.advanceTimersByTime(STORED_WRITE_MS);
    expect(disk.has(HOST)).toBe(true);
  });

  it('deletes at the start the files of computers that are not paired', async () => {
    const { files, disk } = earlier();
    files.write('gone', 'state.json', '{}');
    pair(host());
    stop = startStoredData(files);
    await settle();
    expect([...disk.keys()]).toEqual([HOST]);
  });

  it('writes what waits when the app goes to the background, and never a key or a token', () => {
    const { files, names, everything } = memoryFiles();
    pair(host());
    stop = startStoredData(files);
    useLiveStore.getState().applyState(HOST, state(1));
    useLiveStore.getState().setCommands(HOST, PANE, [{ name: 'COMMAND-SECRET' } as never]);
    expect(names()).toEqual([]);
    const onChange = jest.mocked(AppState.addEventListener).mock.calls.at(-1)![1] as (next: string) => void;
    onChange('background');
    expect(names()).toEqual(['state.json']);
    expect(everything()).not.toMatch(/TOKEN|PUBLIC-KEY|COMMAND-SECRET/);
  });

  it('forgets a pane that is gone from the computer', async () => {
    const { files, names } = earlier();
    pair(host());
    stop = startStoredData(files);
    await loadStoredDetail(HOST, PANE);
    forgetStoredDetail(HOST, PANE);
    expect(useStoredStore.getState().details).toEqual({});
    expect(names().some((name) => name.startsWith('detail-'))).toBe(false);
  });
});
