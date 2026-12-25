import { AppState } from 'react-native';
import { KEY_SEPARATOR } from '@/lib/keys';
import { cacheStoredFiles, createStoredData, type StoredData, type StoredFiles } from '@/lib/stored-data';
import { useBotsStore, type BotsByHost } from '@/store/bots';
import { onHostRemoved, useHostsStore } from '@/store/hosts';
import { heldSessionDetail, useLiveStore } from '@/store/live';
import { useLoopsStore, type LoopsByHost } from '@/store/loops';
import { storedDetailKey, useStoredStore, type StoredListKind } from '@/store/stored';

/**
 * MC-545: writes what the live stores receive to the phone's files, and reads the files back once after a cold start. It runs
 * with the app's screens only (`StoredDataRoot`): a push or a widget handled with the app closed neither reads nor writes one.
 */

type Live = ReturnType<typeof useLiveStore.getState>;
const NOTHING: Pick<Live, 'states' | 'details' | 'capabilities' | 'hostIdentity'> = {
  states: {},
  details: {},
  capabilities: {},
  hostIdentity: {},
};

let running: StoredData | undefined;
let markStarted: () => void = () => undefined;
/** Settles once the files are in use: a conversation opened by a link can ask before the root has started. */
const started = new Promise<void>((resolve) => {
  markStarted = resolve;
});

/**
 * The pairing (`pairedAt`) each host's files were last deleted for. Until it is paired again nothing of it is written: an answer
 * still under way when it was removed or refused must not bring a file back.
 */
const ended = new Map<string, string>();

function pairingOf(hostId: string): string | undefined {
  const host = useHostsStore.getState().hosts.find((entry) => entry.id === hostId);
  return host && (host.pairedAt ?? '');
}

/** Whether this host's data may be kept: paired, not refused, and not of a pairing that ended. */
function mayKeep(hostId: string): boolean {
  const { keys, tokens } = useHostsStore.getState();
  const pairing = pairingOf(hostId);
  return pairing !== undefined && Boolean(keys[hostId] || tokens[hostId]) && ended.get(hostId) !== pairing;
}

onHostRemoved((hostId) => {
  ended.set(hostId, pairingOf(hostId) ?? '');
  useStoredStore.getState().clearHost(hostId);
  running?.removeHost(hostId);
});

/** Whether the computer itself has answered for this part since the app started; a stored one is then no longer shown. */
function answered(kind: StoredListKind, hostId: string): boolean {
  if (kind === 'state') return useLiveStore.getState().states[hostId] !== undefined;
  if (kind === 'info') return useLiveStore.getState().capabilities[hostId] !== undefined;
  const entry = (kind === 'bots' ? useBotsStore : useLoopsStore).getState().hosts[hostId];
  return entry !== undefined && (entry.data !== undefined || entry.unsupported);
}

async function hydrateList(data: StoredData, kind: StoredListKind): Promise<void> {
  await Promise.all(
    useHostsStore.getState().hosts.map(async ({ id }) => {
      if (!mayKeep(id) || answered(kind, id)) return;
      const record = await data.readList(id, kind);
      // The computer may have answered, or been removed, while the file was read.
      if (record && running === data && mayKeep(id) && !answered(kind, id)) useStoredStore.getState().putList(kind, id, record);
    }),
  );
}

async function hydrate(data: StoredData): Promise<void> {
  // What the first screen draws comes first.
  await Promise.all([hydrateList(data, 'state'), hydrateList(data, 'info')]);
  await Promise.all([hydrateList(data, 'bots'), hydrateList(data, 'loops')]);
  if (running !== data) return;
  data.sweep(useHostsStore.getState().hosts.flatMap(({ id }) => (mayKeep(id) ? [id] : [])));
}

/** Reads one conversation's file when it is opened and the computer has not sent it yet. */
export async function loadStoredDetail(hostId: string, sessionId: string): Promise<void> {
  await started;
  const data = running;
  if (!data || !mayKeep(hostId) || heldSessionDetail(hostId, sessionId)) return;
  if (useStoredStore.getState().details[storedDetailKey(hostId, sessionId)]) return;
  const record = await data.readDetail(hostId, sessionId);
  if (!record || record.data.session.id !== sessionId) return;
  if (running !== data || !mayKeep(hostId) || heldSessionDetail(hostId, sessionId)) return;
  useStoredStore.getState().putDetail(hostId, sessionId, record);
}

/** The pane is gone from the computer: so is what the phone kept of it. */
export function forgetStoredDetail(hostId: string, sessionId: string): void {
  useStoredStore.getState().dropDetail(hostId, sessionId);
  running?.removeDetail(hostId, sessionId);
}

/** Starts keeping and reading back; the returned call writes what waits and stops. */
export function startStoredData(files: StoredFiles = cacheStoredFiles, now: () => number = Date.now): () => void {
  const data = createStoredData({ files, now });
  running = data;
  markStarted();

  /** One live answer: the stored one is dropped, the new one is written soon. */
  const keepList = <Kind extends StoredListKind>(kind: Kind, hostId: string, value: Parameters<typeof data.saveList<Kind>>[2], at: number) => {
    useStoredStore.getState().dropList(kind, hostId);
    if (mayKeep(hostId)) data.saveList(hostId, kind, value, at);
  };

  const onLive = (live: Pick<Live, keyof typeof NOTHING>, before: Pick<Live, keyof typeof NOTHING>): void => {
    if (live.states !== before.states) {
      for (const [hostId, state] of Object.entries(live.states)) {
        if (state !== before.states[hostId]) keepList('state', hostId, state, now());
      }
    }
    if (live.capabilities !== before.capabilities || live.hostIdentity !== before.hostIdentity) {
      for (const [hostId, capabilities] of Object.entries(live.capabilities)) {
        const identity = live.hostIdentity[hostId];
        if (capabilities === before.capabilities[hostId] && identity === before.hostIdentity[hostId]) continue;
        keepList('info', hostId, identity ? { capabilities, identity } : { capabilities }, now());
      }
    }
    if (live.details !== before.details) {
      for (const [key, detail] of Object.entries(live.details)) {
        if (detail === before.details[key]) continue;
        const [hostId = '', sessionId = ''] = key.split(KEY_SEPARATOR);
        useStoredStore.getState().dropDetail(hostId, sessionId);
        if (mayKeep(hostId)) data.saveDetail(hostId, sessionId, detail, now());
      }
    }
  };

  const onLists = (kind: 'bots' | 'loops', hosts: BotsByHost | LoopsByHost, before: BotsByHost | LoopsByHost): void => {
    if (hosts === before) return;
    for (const [hostId, entry] of Object.entries(hosts)) {
      const was = before[hostId];
      if (entry.unsupported) {
        // An older desktop app than the one that sent them: it has none to show.
        if (!was?.unsupported) {
          useStoredStore.getState().dropList(kind, hostId);
          data.removeList(hostId, kind);
        }
      } else if (entry.data && entry.data !== was?.data) {
        keepList(kind, hostId, entry.data, now());
      }
    }
  };

  onLive(useLiveStore.getState(), NOTHING);
  onLists('bots', useBotsStore.getState().hosts, {});
  onLists('loops', useLoopsStore.getState().hosts, {});

  let hydrated = false;
  const hydrateOnce = (): void => {
    if (hydrated || !useHostsStore.getState().loaded) return;
    hydrated = true;
    void hydrate(data).catch(() => undefined);
  };
  hydrateOnce();

  const stops = [
    useLiveStore.subscribe(onLive),
    useBotsStore.subscribe((next, before) => onLists('bots', next.hosts, before.hosts)),
    useLoopsStore.subscribe((next, before) => onLists('loops', next.hosts, before.hosts)),
    useHostsStore.subscribe(hydrateOnce),
  ];
  const appState = AppState.addEventListener('change', (state) => {
    if (state === 'background') data.flush();
  });

  return () => {
    for (const stop of stops) stop();
    appState.remove();
    data.flush();
    if (running === data) running = undefined;
  };
}
