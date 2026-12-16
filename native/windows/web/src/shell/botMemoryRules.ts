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
  /** MC-448: the notes chosen for this bot's new conversations (새 대화에도 적용), in their order. */
  applied?: string[];
  /** MC-448: what the next new conversation is told, as the host tells it: the chosen notes, then the newest others. */
  sent?: string[];
  /** MC-448: the most the chosen notes take, in bytes as told ([`toldBytes`]). */
  appliedMax?: number;
  promptMax?: number;
}

/** MC-448: `botMemoryEdit`'s ops: 고정 (display only), 새 대화에도 적용 and its 해제 and 모두 해제, 삭제, and the reference files. */
export type BotMemoryEditOp = 'add' | 'remove' | 'pin' | 'unpin' | 'delete' | 'apply' | 'unapply' | 'clearApplied';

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

/** MC-448: what a note takes of what a new conversation is told, in bytes as the host counts it: `- note` and its line end. */
export function toldBytes(note: string): number {
  return new TextEncoder().encode(note).length + 3;
}

export function bytesOf(notes: readonly string[]): number {
  return notes.reduce((sum, note) => sum + toldBytes(note), 0);
}

/** MC-448: whether choosing `note` fits beside the chosen ones; when not, by how much, and which chosen notes (the longest first)
 * would make room if shortened or let go. Nothing is let go by itself: the person decides. */
export interface ApplyCheck { fits: boolean; bytes: number; max: number; over: number; trim: { note: string; bytes: number }[] }

export function applyCheck(state: Pick<BotMemoryState, 'applied' | 'appliedMax'>, note: string): ApplyCheck {
  const others = (state.applied ?? []).filter((n) => n !== note);
  const max = state.appliedMax ?? 3072;
  const bytes = bytesOf(others) + toldBytes(note);
  const over = Math.max(0, bytes - max);
  const trim: ApplyCheck['trim'] = [];
  if (over > 0) {
    let freed = 0;
    for (const n of [...others].sort((a, b) => toldBytes(b) - toldBytes(a))) {
      if (freed >= over) break;
      trim.push({ note: n, bytes: toldBytes(n) });
      freed += toldBytes(n);
    }
  }
  return { fits: over === 0, bytes, max, over, trim };
}

/** MC-448: the notes not told this time (no room left beside the chosen and newer ones). */
export function notSent(state: Pick<BotMemoryState, 'notes' | 'sent'>): number {
  const sent = new Set(state.sent ?? []);
  return state.notes.filter((n) => !sent.has(n)).length;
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
