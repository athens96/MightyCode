import { Directory, File, Paths } from 'expo-file-system';
import type {
  LogActivity,
  LogEntry,
  MobileBots,
  MobileLoops,
  MobileSessionDetail,
  MobileSessionSummary,
  MobileState,
  MobileUsage,
  QueuedItem,
} from '@/api/types';
import { hostFiltersBackground } from '@/lib/background-work';
import { parseBots } from '@/lib/bots';
import { parseCapabilities } from '@/lib/capabilities';
import { parseLoops } from '@/lib/loops';
import type { Stored, StoredInfo, StoredListKind, StoredLists } from '@/store/stored';

/**
 * MC-545: the last data of each paired computer, kept as JSON files in the app's private cache directory, so a cold start has
 * something to show before a tunnel opens. The OS may purge the directory and device backups leave it out; both are fine.
 *
 * One directory per host, one file per record: `info`, `state`, `bots`, `loops` and one per opened session. Never kept: keys and
 * tokens, commands, files and attachments, browser approvals, screen sharing, and anything waiting for the person's answer (a
 * permission, a question, a bot approval), which would be stale by the time it is read. The same functions clean a record on its
 * way in and check it on its way out, so a file from another version of the app is dropped, never drawn.
 */

/** Moves whenever a stored shape changes: files of another version are deleted. */
export const STORED_VERSION = 1;
/** Conversations kept per computer; the ones updated longest ago go first. */
export const MAX_STORED_DETAILS = 20;
/** The newest log entries kept of a conversation (the host's own window). */
export const MAX_STORED_ENTRIES = 80;
/** The longest file, in characters: a longer record is cut to its newest part, or not kept. */
export const MAX_STORED_CHARS = 512 * 1024;
export const MAX_STORED_AGE_MS = 30 * 24 * 60 * 60 * 1000;
/** A file is written at most this often, however fast its record moves. */
export const STORED_WRITE_MS = 5_000;
/** An unchanged record is written again this often, so its time stays about right. */
export const STORED_REFRESH_MS = 10 * 60 * 1000;

const STATUSES: ReadonlySet<string> = new Set(['idle', 'running', 'completed', 'error', 'stopped']);

type Raw = Record<string, unknown>;

function record(value: unknown): Raw | undefined {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Raw) : undefined;
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

function count(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

/** `source`'s fields of these names that hold a value of the type. */
function pick(source: Raw, type: 'string' | 'number' | 'boolean', names: readonly string[]): Raw {
  const out: Raw = {};
  for (const name of names) {
    const value = source[name];
    if (typeof value === type && (type !== 'number' || Number.isFinite(value))) out[name] = value;
  }
  return out;
}

/**
 * A pane as it is stored. What it was waiting for is gone from it (the counts, the desktop's mark, a child's "waiting"): it may
 * have been answered since, and a count here would send the person to a request the phone cannot show.
 */
function cleanSession(value: unknown): MobileSessionSummary | undefined {
  const raw = record(value);
  if (!raw) return undefined;
  const words = pick(raw, 'string', ['id', 'workspaceId', 'title', 'kind', 'provider', 'model', 'status', 'updatedAt']);
  if (Object.keys(words).length < 8 || !words.id || !STATUSES.has(words.status as string)) return undefined;
  const out: Raw = {
    ...words,
    revision: count(raw.revision),
    pendingPermissions: 0,
    pendingQuestions: 0,
    queued: count(raw.queued),
    terminal: raw.terminal === true,
    ...pick(raw, 'string', ['resolvedModel', 'agentViewMode', 'mightyStyle', 'styleId', 'titleMode', 'parentSessionId']),
    ...pick(raw, 'boolean', ['sandboxed', 'ownFolder']),
  };
  if (typeof raw.childState === 'string' && raw.childState !== 'waiting') out.childState = raw.childState;
  const preview = record(raw.preview);
  if (typeof preview?.kind === 'string' && typeof preview.text === 'string') out.preview = { kind: preview.kind, text: preview.text };
  const waiting = record(raw.waiting);
  if (waiting) {
    out.waiting = {
      agents: count(waiting.agents),
      commands: count(waiting.commands),
      others: count(waiting.others),
      total: count(waiting.total),
    };
  }
  const worktree = record(raw.worktree);
  if (typeof worktree?.branch === 'string' && typeof worktree.base === 'string') {
    out.worktree = { branch: worktree.branch, base: worktree.base, port: count(worktree.port) };
  }
  return out as unknown as MobileSessionSummary;
}

/** The pane list as it is stored: no desktop update, no revisions of what is not kept. */
export function cleanState(value: unknown): MobileState | undefined {
  const raw = record(value);
  if (!raw || typeof raw.hostName !== 'string' || !Array.isArray(raw.workspaces) || !Array.isArray(raw.sessions)) return undefined;
  return {
    protocol: count(raw.protocol),
    revision: count(raw.revision),
    hostName: raw.hostName,
    workspaces: raw.workspaces.flatMap((item) => {
      const workspace = record(item);
      return typeof workspace?.id === 'string' && typeof workspace.name === 'string' && typeof workspace.path === 'string'
        ? [{ id: workspace.id, name: workspace.name, path: workspace.path }]
        : [];
    }),
    sessions: raw.sessions.flatMap((item) => cleanSession(item) ?? []),
  };
}

export function cleanInfo(value: unknown): StoredInfo | undefined {
  const raw = record(value);
  if (!raw || !Array.isArray(raw.capabilities)) return undefined;
  const info: StoredInfo = { capabilities: parseCapabilities({ capabilities: raw.capabilities as string[] }) };
  const identity = record(raw.identity);
  if (identity) info.identity = pick(identity, 'string', ['platform', 'appVersion']);
  return info;
}

/** What is stored was parsed before: a one-time request kept its `pane` only while its chat was there, so it is there. */
function withChats(value: unknown): unknown {
  const bot = record(value);
  const home = record(bot?.home);
  if (!home || !Array.isArray(home.once)) return value;
  const once = home.once.map((item) => {
    const card = record(item);
    return card?.pane ? { ...card, chatAlive: true } : item;
  });
  return { ...bot, home: { ...home, once } };
}

/** The bots as they are stored: without the approvals and the one-time drafts that wait for an answer. */
export function cleanBots(value: unknown): MobileBots | undefined {
  const raw = record(value);
  if (!raw || !Array.isArray(raw.bots)) return undefined;
  const data = parseBots({ ...raw, bots: raw.bots.map(withChats) });
  return {
    ...data,
    approvals: [],
    bots: data.bots.map((bot) => {
      if (!bot.home?.onceDraft) return bot;
      const home = { ...bot.home };
      delete home.onceDraft;
      return { ...bot, home };
    }),
  };
}

export function cleanLoops(value: unknown): MobileLoops | undefined {
  return Array.isArray(record(value)?.loops) ? parseLoops(value) : undefined;
}

function cleanEntry(value: unknown): LogEntry | undefined {
  const raw = record(value);
  if (!raw) return undefined;
  const words = pick(raw, 'string', ['id', 'kind', 'text', 'timestamp']);
  if (Object.keys(words).length < 4) return undefined;
  const entry = { ...words, ...pick(raw, 'string', ['provider']) } as unknown as LogEntry;
  const activity = record(raw.activity);
  if (activity) {
    const said = pick(activity, 'string', ['id', 'kind', 'state', 'summary']);
    if (Object.keys(said).length === 4) {
      entry.activity = {
        ...said,
        ...pick(activity, 'string', ['toolName', 'output', 'provider']),
        ...pick(activity, 'number', ['durationMs']),
      } as unknown as LogActivity;
    }
  }
  const source = record(raw.source);
  if (typeof source?.kind === 'string') entry.source = { kind: source.kind, ...pick(source, 'string', ['name']) };
  return entry;
}

/** A row whose work had not ended loses its start: read back, its time would go on counting as if the work still ran. */
function stopRow(value: unknown): unknown {
  const row = record(value);
  if (!row || row.startedAt === undefined || (row.endedAt !== undefined && row.endedAt !== null)) return value;
  const out = { ...row };
  delete out.startedAt;
  return out;
}

/** A request's blocks and its progress with their running clocks stopped. */
function stopRun(value: unknown): unknown {
  const run = record(value);
  if (!run) return value;
  const out = { ...run };
  if (Array.isArray(run.blocks)) {
    out.blocks = run.blocks.map((item) => {
      const block = record(item);
      return block?.card === undefined ? item : { ...block, card: stopRow(block.card) };
    });
  }
  const progress = record(run.progress);
  if (progress) {
    out.progress = { ...progress, rows: list(progress.rows).map(stopRow) };
    if (Array.isArray(progress.background)) (out.progress as Raw).background = progress.background.map(stopRow);
  }
  return out;
}

/**
 * A conversation as it is stored: its newest entries, its blocks (read through `normalizeMighty`, which checks them) and its
 * figures. The requests waiting, the guided panel, the settings, the "send to" list and the running background work are left out:
 * each of them is something to act on. So is the entries' mark, so the file can never be the base of a delta (MC-53).
 */
export function cleanDetail(value: unknown): MobileSessionDetail | undefined {
  const raw = record(value);
  const session = cleanSession(raw?.session);
  if (!raw || !session || !Array.isArray(raw.entries)) return undefined;
  const entries: LogEntry[] = [];
  let room = MAX_STORED_CHARS * 0.6;
  // From the newest back, while they fit.
  for (const item of raw.entries.slice(-MAX_STORED_ENTRIES).reverse()) {
    const entry = cleanEntry(item);
    if (!entry) continue;
    room -= entry.text.length + (entry.activity?.output?.length ?? 0) + (entry.activity?.summary.length ?? 0) + 200;
    if (room < 0) break;
    entries.push(entry);
  }
  const detail: MobileSessionDetail = {
    protocol: count(raw.protocol),
    revision: count(raw.revision),
    session,
    entries: entries.reverse(),
    permissions: [],
    queued: list(raw.queued).flatMap((item): QueuedItem[] => {
      const row = record(item);
      return typeof row?.id === 'string' && typeof row.text === 'string' ? [{ id: row.id, text: row.text }] : [];
    }),
    ...pick(raw, 'number', ['elapsedSeconds', 'backgroundDone']),
  };
  const usage = record(raw.usage);
  if (usage) {
    detail.usage = {
      ...pick(usage, 'string', ['model']),
      ...pick(usage, 'number', ['contextUsedTokens', 'contextWindowTokens', 'contextPercent', 'totalTokens', 'costUSD']),
    } as MobileUsage;
  }
  const mighty = record(raw.mighty);
  if (mighty) {
    const kept = { ...mighty };
    for (const acting of ['panel', 'panelUnreadable', 'ouroboros']) delete kept[acting];
    if (Array.isArray(kept.runs)) kept.runs = kept.runs.map(stopRun);
    detail.mighty = kept as unknown as NonNullable<MobileSessionDetail['mighty']>;
    // The strip that says the host moves background blocks to their own runs is not kept; that it does is.
    if (hostFiltersBackground(raw)) detail.backgroundDone ??= 0;
  }
  return detail;
}

const CLEAN: { [Kind in StoredListKind]: (value: unknown) => StoredLists[Kind] | undefined } = {
  info: cleanInfo,
  state: cleanState,
  bots: cleanBots,
  loops: cleanLoops,
};

/** A smaller version of a record that is too long for its file, or undefined when there is nothing left to cut. */
function smaller(name: string, data: unknown): unknown {
  if (name === 'bots') {
    const bots = data as MobileBots;
    return bots.reports.length === 0 ? undefined : { ...bots, reports: bots.reports.slice(0, Math.floor(bots.reports.length / 2)) };
  }
  if (name === 'loops') {
    const loops = data as MobileLoops;
    if (loops.loops.length < 2) return undefined;
    const active = (state: string) => (state === 'running' || state === 'paused' ? 0 : 1);
    const ordered = [...loops.loops].sort(
      (a, b) => active(a.state) - active(b.state) || (b.startedAt ?? '').localeCompare(a.startedAt ?? ''),
    );
    return { ...loops, loops: ordered.slice(0, Math.floor(ordered.length / 2)) };
  }
  if (name.startsWith(DETAIL_PREFIX)) {
    const detail = data as MobileSessionDetail;
    const runs = Array.isArray(detail.mighty?.runs) ? detail.mighty.runs : [];
    if (detail.mighty && runs.length > 1) {
      return { ...detail, mighty: { ...detail.mighty, runs: runs.slice(-Math.floor(runs.length / 2)) } };
    }
    if (detail.mighty) return { ...detail, mighty: undefined };
    return detail.entries.length < 2 ? undefined : { ...detail, entries: detail.entries.slice(-Math.floor(detail.entries.length / 2)) };
  }
  return undefined;
}

// ------------------------------------------------------------------ the files

export interface StoredFileInfo {
  name: string;
  /** Milliseconds since the epoch; 0 when unknown. */
  modifiedAt: number;
}

/** Where the files are kept. Any call may throw; the caller reads that as "nothing stored". */
export interface StoredFiles {
  hosts(): string[];
  list(hostId: string): StoredFileInfo[];
  read(hostId: string, name: string): Promise<string | null>;
  /** Whole or not at all: a crash in the middle leaves the old file. */
  write(hostId: string, name: string, text: string): void;
  remove(hostId: string, name: string): void;
  removeHost(hostId: string): void;
}

const ROOT = 'stored-data';
const HOST_PREFIX = 'h-';

function root(): Directory | undefined {
  // Absent under jest and on the web: nothing is stored there.
  if (typeof Directory !== 'function' || typeof File !== 'function' || !Paths?.cache) return undefined;
  return new Directory(Paths.cache, ROOT);
}

function hostDirectory(hostId: string): Directory | undefined {
  const base = root();
  return base ? new Directory(base, `${HOST_PREFIX}${hostId}`) : undefined;
}

export const cacheStoredFiles: StoredFiles = {
  hosts: () => {
    const base = root();
    if (!base?.exists) return [];
    return base.list().flatMap((entry) => (entry.name.startsWith(HOST_PREFIX) ? [entry.name.slice(HOST_PREFIX.length)] : []));
  },
  list: (hostId) => {
    const directory = hostDirectory(hostId);
    if (!directory?.exists) return [];
    return directory
      .list()
      .flatMap((entry) => (entry instanceof File ? [{ name: entry.name, modifiedAt: entry.modificationTime ?? 0 }] : []));
  },
  read: async (hostId, name) => {
    const directory = hostDirectory(hostId);
    if (!directory) return null;
    const file = new File(directory, name);
    return file.exists ? file.text() : null;
  },
  write: (hostId, name, text) => {
    const directory = hostDirectory(hostId);
    if (!directory) return;
    if (!directory.exists) directory.create({ intermediates: true, idempotent: true });
    const temp = new File(directory, `${name}.tmp`);
    if (temp.exists) temp.delete();
    temp.create();
    temp.write(text);
    temp.moveSync(new File(directory, name), { overwrite: true });
  },
  remove: (hostId, name) => {
    const directory = hostDirectory(hostId);
    if (!directory) return;
    for (const file of [new File(directory, name), new File(directory, `${name}.tmp`)]) if (file.exists) file.delete();
  },
  removeHost: (hostId) => {
    const directory = hostDirectory(hostId);
    if (directory?.exists) directory.delete();
  },
};

// ------------------------------------------------------------------ reading and writing them

const DETAIL_PREFIX = 'detail-';
const SUFFIX = '.json';

/** A session's file: every character a file name may not hold is written as its code. */
function detailName(sessionId: string): string {
  return `${DETAIL_PREFIX}${sessionId.replace(/[^A-Za-z0-9-]/g, (ch) => `_${ch.charCodeAt(0).toString(16)}_`)}`;
}

interface Envelope {
  version: number;
  hostId: string;
  name: string;
  receivedAt: number;
  data: unknown;
}

interface Waiting {
  hostId: string;
  name: string;
  receivedAt: number;
  data: unknown;
  clean: (value: unknown) => unknown;
  timer: ReturnType<typeof setTimeout>;
}

export type StoredData = ReturnType<typeof createStoredData>;

export function createStoredData({ files, now = Date.now }: { files: StoredFiles; now?: () => number }) {
  const waiting = new Map<string, Waiting>();
  /** What each file holds, to tell a record that did not change; the text itself only for the short lists. */
  const written = new Map<string, { mark: string; at: number }>();
  /** Bumped when a host's files are deleted, so a read under way then gives nothing back. */
  const epochs = new Map<string, number>();

  const pathOf = (hostId: string, name: string): string => `${hostId}/${name}`;

  /** A failure of the file system only means less is stored. */
  function quietly(run: () => void): void {
    try {
      run();
    } catch {
      // Tried again with the next change.
    }
  }

  function cancel(path: string): void {
    const entry = waiting.get(path);
    if (!entry) return;
    clearTimeout(entry.timer);
    waiting.delete(path);
  }

  function removeFile(hostId: string, name: string): void {
    const path = pathOf(hostId, name);
    cancel(path);
    written.delete(path);
    quietly(() => files.remove(hostId, `${name}${SUFFIX}`));
  }

  /** Keeps the newest `MAX_STORED_DETAILS` conversations of a host. `latest` was just written: a clock set back cannot make it old. */
  function trimDetails(hostId: string, latest?: string): void {
    const details = files.list(hostId).filter((file) => file.name.startsWith(DETAIL_PREFIX) && file.name.endsWith(SUFFIX));
    const first = (name: string) => Number(name === `${latest}${SUFFIX}`);
    details.sort((a, b) => first(b.name) - first(a.name) || b.modifiedAt - a.modifiedAt);
    for (const file of details.slice(MAX_STORED_DETAILS)) removeFile(hostId, file.name.slice(0, -SUFFIX.length));
  }

  function writeNow({ hostId, name, receivedAt, data, clean }: Waiting): void {
    const path = pathOf(hostId, name);
    const last = written.get(path);
    const fresh = last !== undefined && now() - last.at < STORED_REFRESH_MS;
    const detail = name.startsWith(DETAIL_PREFIX);
    // A conversation is long, so whether it moved is read from its figures; a list is compared by its text.
    let mark = detail ? detailMark(data as MobileSessionDetail) : '';
    if (detail && fresh && last.mark === mark) return;
    let kept = clean(data);
    let body = kept === undefined ? '' : JSON.stringify(kept);
    while (kept !== undefined && body.length > MAX_STORED_CHARS) {
      kept = smaller(name, kept);
      body = kept === undefined ? '' : JSON.stringify(kept);
    }
    if (kept === undefined) {
      removeFile(hostId, name);
      return;
    }
    if (!detail) {
      mark = body;
      if (fresh && last.mark === mark) return;
    }
    const head = JSON.stringify({ version: STORED_VERSION, hostId, name, receivedAt });
    files.write(hostId, `${name}${SUFFIX}`, `${head.slice(0, -1)},"data":${body}}`);
    written.set(path, { mark, at: now() });
    if (detail && last === undefined) trimDetails(hostId, name);
  }

  function queue(hostId: string, name: string, data: unknown, receivedAt: number, clean: (value: unknown) => unknown): void {
    const path = pathOf(hostId, name);
    const held = waiting.get(path);
    if (held) {
      held.data = data;
      held.receivedAt = receivedAt;
      return;
    }
    const timer = setTimeout(() => {
      const entry = waiting.get(path);
      waiting.delete(path);
      if (entry) quietly(() => writeNow(entry));
    }, STORED_WRITE_MS);
    waiting.set(path, { hostId, name, data, receivedAt, clean, timer });
  }

  async function read<T>(hostId: string, name: string, clean: (value: unknown) => T | undefined): Promise<Stored<T> | undefined> {
    const epoch = epochs.get(hostId) ?? 0;
    let text: string | null;
    try {
      text = await files.read(hostId, `${name}${SUFFIX}`);
    } catch {
      return undefined;
    }
    // Deleted, or about to be replaced, while it was being read.
    if (text === null || (epochs.get(hostId) ?? 0) !== epoch || waiting.has(pathOf(hostId, name))) return undefined;
    try {
      const envelope = JSON.parse(text) as Partial<Envelope> | null;
      const age = now() - (envelope?.receivedAt ?? Number.NaN);
      if (
        envelope?.version === STORED_VERSION &&
        envelope.hostId === hostId &&
        envelope.name === name &&
        // A clock set back since leaves a time ahead of it: a day of that is let be.
        age <= MAX_STORED_AGE_MS &&
        age > -24 * 60 * 60 * 1000
      ) {
        const data = clean(envelope.data);
        if (data !== undefined) return { data, receivedAt: Math.min(envelope.receivedAt!, now()) };
      }
    } catch {
      // Unreadable: deleted below.
    }
    removeFile(hostId, name);
    return undefined;
  }

  return {
    saveList<Kind extends StoredListKind>(hostId: string, kind: Kind, data: StoredLists[Kind], receivedAt: number): void {
      queue(hostId, kind, data, receivedAt, CLEAN[kind]);
    },
    saveDetail(hostId: string, sessionId: string, data: MobileSessionDetail, receivedAt: number): void {
      queue(hostId, detailName(sessionId), data, receivedAt, cleanDetail);
    },
    readList<Kind extends StoredListKind>(hostId: string, kind: Kind): Promise<Stored<StoredLists[Kind]> | undefined> {
      return read(hostId, kind, CLEAN[kind]);
    },
    readDetail(hostId: string, sessionId: string): Promise<Stored<MobileSessionDetail> | undefined> {
      return read(hostId, detailName(sessionId), cleanDetail);
    },
    removeList: (hostId: string, kind: StoredListKind): void => removeFile(hostId, kind),
    removeDetail: (hostId: string, sessionId: string): void => removeFile(hostId, detailName(sessionId)),

    /** Deletes everything of a host, with the writes still waiting: none of them brings a file back. */
    removeHost(hostId: string): void {
      epochs.set(hostId, (epochs.get(hostId) ?? 0) + 1);
      const prefix = pathOf(hostId, '');
      for (const path of [...waiting.keys()]) if (path.startsWith(prefix)) cancel(path);
      for (const path of [...written.keys()]) if (path.startsWith(prefix)) written.delete(path);
      quietly(() => files.removeHost(hostId));
    },

    /** Writes what waits now: the app is going to the background and may not come back. */
    flush(): void {
      for (const [path, entry] of [...waiting]) {
        cancel(path);
        quietly(() => writeNow(entry));
      }
    },

    /** Deletes the files of hosts not in `hostIds`, the expired ones and the conversations over the limit. */
    sweep(hostIds: readonly string[]): void {
      quietly(() => {
        const paired = new Set(hostIds);
        for (const hostId of files.hosts()) {
          if (!paired.has(hostId)) {
            quietly(() => files.removeHost(hostId));
            continue;
          }
          quietly(() => {
            for (const file of files.list(hostId)) {
              const expired = file.modifiedAt > 0 && now() - file.modifiedAt > MAX_STORED_AGE_MS;
              // A `.tmp` here is a write the app did not live to finish.
              if (expired || !file.name.endsWith(SUFFIX)) quietly(() => files.remove(hostId, file.name));
            }
            trimDetails(hostId);
          });
        }
      });
    },
  };
}

function detailMark(detail: MobileSessionDetail): string {
  const last = detail.entries[detail.entries.length - 1];
  return [detail.revision, detail.session.status, detail.session.updatedAt, detail.entries.length, last?.id, last?.text.length].join('|');
}
