// MC-330: a tool output the host sent as a preview (`outputCut`), fetched whole with `activityOutput` when its block is unfolded.
// The fetched outputs are kept in a small LRU bounded by size and dropped when their pane closes (pictures/paneCleanup.ts).

/** The most the kept outputs may weigh together, counted as the JS heap holds them (two bytes a UTF-16 unit). */
export const MaximumOutputBytes = 2 * 1024 * 1024;

const kept = new Map<string, string>();
let keptBytes = 0;

const weight = (text: string) => text.length * 2;

/** The key of one output: its pane, its entry and its size (an output that grew is a new one). */
export function outputKey(paneId: string, entryId: string, bytes: number | undefined): string {
  return paneId + '\n' + entryId + '\n' + (bytes ?? 0);
}

/** A kept output, made the most recently used. */
export function cachedOutput(key: string): string | undefined {
  const text = kept.get(key);
  if (text === undefined) return undefined;
  kept.delete(key);
  kept.set(key, text);
  return text;
}

/** Keeps `text` under `key`, dropping the least recently used ones past {@link MaximumOutputBytes}; one larger than that is not kept. */
export function rememberOutput(key: string, text: string): void {
  const previous = kept.get(key);
  if (previous !== undefined) {
    kept.delete(key);
    keptBytes -= weight(previous);
  }
  if (weight(text) > MaximumOutputBytes) return;
  kept.set(key, text);
  keptBytes += weight(text);
  for (const [oldest, value] of kept) {
    if (keptBytes <= MaximumOutputBytes) break;
    kept.delete(oldest);
    keptBytes -= weight(value);
  }
}

const paneOf = (key: string) => key.slice(0, key.indexOf('\n'));

/** Drops the outputs of pane `paneId`; how many went. */
export function releasePaneOutputs(paneId: string): number {
  return pruneWhere((pane) => pane === paneId);
}

/** Drops the outputs of every pane not in `livePaneIds`; how many went. */
export function prunePaneOutputs(livePaneIds: ReadonlySet<string>): number {
  return pruneWhere((pane) => !livePaneIds.has(pane));
}

function pruneWhere(gone: (paneId: string) => boolean): number {
  let dropped = 0;
  for (const [key, value] of kept) {
    if (!gone(paneOf(key))) continue;
    kept.delete(key);
    keptBytes -= weight(value);
    dropped += 1;
  }
  return dropped;
}

/** What is kept now (tests). */
export function keptOutputs(): { count: number; bytes: number } {
  return { count: kept.size, bytes: keptBytes };
}

/** Forgets every kept output (tests). */
export function clearOutputs(): void {
  kept.clear();
  keptBytes = 0;
}
