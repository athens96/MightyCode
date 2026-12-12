// MC-184: the bot memory panel's data and its pure rules (BotMemory.tsx): a bot's notes, the person's USER.md shared by every bot,
// the tidy draft's diff and the search over what bots kept (bot_memory.rs, bot_memory_index.rs).

export type BotMemoryTab = 'notes' | 'user' | 'search' | 'skills';
/** MC-186: 스킬 is the fourth tab. */
export const botMemoryTabs: readonly BotMemoryTab[] = ['notes', 'user', 'search', 'skills'];

/** `botMemoryState`'s answer. */
export interface BotMemoryState {
  handle?: string | null;
  notes: string[];
  pinned?: string[];
  references?: string[];
  referenceBodies?: Record<string, string>;
  maxNotes: number;
  tidyAt: number;
  tidyOffered: boolean;
  user: string;
  userMax: number;
  flush: boolean;
  summaries?: boolean;
}

export interface DiffLine { kind: 'same' | 'removed' | 'added'; text: string }

/** `botMemoryTidyDraft`'s answer: read-only until the person applies it. */
export interface TidyDraft {
  draft: string;
  diff: DiffLine[];
  before: number;
  after: number;
  secrets: number;
}

export interface MemoryHit { workspaceId?: string | null; kind: 'note' | 'report' | string; bot: string; at: string; snippet: string }

/** The event that opens the panel (its detail the bot's pane id). */
export const openBotMemoryEvent = 'mighty:open-bot-memory';

export function openBotMemory(paneId: string) {
  window.dispatchEvent(new CustomEvent<{ paneId: string }>(openBotMemoryEvent, { detail: { paneId } }));
}

/** The size the host measures USER.md by: its UTF-8 bytes, trimmed as it is saved. */
export function utf8Bytes(text: string): number {
  return new TextEncoder().encode(text.trim()).length;
}

export function userTooLong(text: string, max: number): boolean {
  return utf8Bytes(text) > max;
}

/** How many lines a draft drops and adds. */
export function diffCounts(diff: readonly DiffLine[]): { removed: number; added: number } {
  return {
    removed: diff.filter((line) => line.kind === 'removed').length,
    added: diff.filter((line) => line.kind === 'added').length,
  };
}

/** Whether the draft may be applied: it changes something and holds no secret. */
export function draftApplicable(draft: TidyDraft | null): boolean {
  if (!draft || draft.secrets > 0) return false;
  const { removed, added } = diffCounts(draft.diff);
  return removed + added > 0;
}

/** The locale key of a hit's kind. */
export function hitKindKey(kind: string): string {
  if (kind === 'session') return 'bot.memory.kind.session';
  return kind === 'report' ? 'bot.memory.kind.report' : 'bot.memory.kind.note';
}

/** A snippet's parts, the words the search found (between « and ») marked. */
export function snippetParts(snippet: string): { text: string; found: boolean }[] {
  const parts: { text: string; found: boolean }[] = [];
  const pattern = /«([^»]*)»/g;
  let last = 0;
  for (let match = pattern.exec(snippet); match; match = pattern.exec(snippet)) {
    if (match.index > last) parts.push({ text: snippet.slice(last, match.index), found: false });
    parts.push({ text: match[1] ?? '', found: true });
    last = match.index + match[0].length;
  }
  if (last < snippet.length) parts.push({ text: snippet.slice(last), found: false });
  return parts;
}
