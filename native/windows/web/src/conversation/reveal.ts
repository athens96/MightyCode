// MC-447: 원래 질문 보기: the chat goes to one entry even when it is far up a long chat, where the list draws only the rows near the
// view (Conversation.tsx's virtual list) and the entry is in no DOM to scroll to. The ask is kept by pane until its chat is drawn and
// has the entry, older entries asked for from the host on the way.

const wanted = new Map<string, string>();
const listeners = new Set<(paneId: string) => void>();

/** Asks the chat of `paneId` to go to the entry `entry` (now if it is drawn, else once it is). */
export function askReveal(paneId: string, entry: string): void {
  wanted.set(paneId, entry);
  for (const listener of listeners) listener(paneId);
}

/** The entry the chat of `paneId` was asked to go to and has not yet. */
export function wantedEntry(paneId: string): string | undefined {
  return wanted.get(paneId);
}

/** The ask of `paneId` is done (or cannot be). */
export function revealDone(paneId: string): void {
  wanted.delete(paneId);
}

/** Calls `listener` with the pane of every new ask; the function returned stops it. */
export function onRevealAsked(listener: (paneId: string) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** What the chat does for the entry asked: scroll to its row `index`, ask the host for older entries first, or give up (it is
 *  in none the host still keeps). */
export type RevealStep = { kind: 'scroll'; index: number } | { kind: 'older' } | { kind: 'gone' };

export function revealStep(entries: readonly { id: string }[], entry: string, logsBefore: number): RevealStep {
  const index = entries.findIndex((e) => e.id === entry);
  if (index >= 0) return { kind: 'scroll', index };
  return logsBefore > 0 ? { kind: 'older' } : { kind: 'gone' };
}

/** The scroll top that puts row `index` (its top at `offsets[index]` below `bodyTop`) in the middle of a view `viewport` high. */
export function revealTop(offsets: Float64Array, index: number, bodyTop: number, viewport: number): number {
  const top = offsets[index] ?? 0;
  const height = (offsets[index + 1] ?? top) - top;
  return Math.max(0, Math.round(bodyTop + top + height / 2 - viewport / 2));
}
