// The conversation's windowing: which entries stand near the viewport, from heights measured once per entry and width
// (an entry not drawn yet is estimated). Pure, so the arithmetic is tested without a browser.
import type { LogEntry } from '../store/models';

/** How far past the viewport entries are still drawn, above and below. */
export const overscanPx = 800;
/** Within this of the bottom the view follows new content (spec §2). */
export const followSlackPx = 32;

/** Measured heights by entry id, one table per width; a width not used for a while is forgotten. */
export class HeightCache {
  private readonly widths = new Map<number, Map<string, number>>();

  get(id: string, width: number): number | undefined {
    return this.widths.get(width)?.get(id);
  }

  /** Records a height; gives back whether it differs from the one known. */
  set(id: string, width: number, height: number): boolean {
    let table = this.widths.get(width);
    if (!table) {
      table = new Map();
      this.widths.set(width, table);
      if (this.widths.size > 4) this.widths.delete(this.widths.keys().next().value as number);
    }
    if (table.get(id) === height) return false;
    table.set(id, height);
    return true;
  }
}

/** A first guess for an entry not measured yet: a line or two per 90 characters, a card's padding. */
export function estimateHeight(entry: LogEntry): number {
  if (entry.activity) return 34;
  if (entry.kind === 'image') return 140;
  const lines = entry.text.split('\n').reduce((count, line) => count + Math.max(1, Math.ceil(line.length / 90)), 0);
  return Math.min(4000, 28 + lines * 20 + (entry.kind === 'assistant' ? 30 : 0));
}

/** Each entry's top: offsets[i] is where entry i starts, offsets[n] the whole height. */
export function layout(entries: readonly LogEntry[], height: (entry: LogEntry) => number): Float64Array {
  const offsets = new Float64Array(entries.length + 1);
  for (let index = 0; index < entries.length; index++) offsets[index + 1] = offsets[index]! + height(entries[index]!);
  return offsets;
}

/** The entries [start, end) that meet the viewport grown by `overscan` on both sides. */
export function visibleRange(offsets: Float64Array, scrollTop: number, viewport: number, overscan = overscanPx): [number, number] {
  const count = offsets.length - 1;
  if (count <= 0) return [0, 0];
  const total = offsets[count]!;
  const top = Math.max(0, Math.min(scrollTop, Math.max(0, total - viewport)) - overscan);
  const bottom = Math.min(total, Math.max(scrollTop, 0) + viewport + overscan);
  // The first entry ending below `top`, then the first starting at or past `bottom`.
  let low = 0, high = count - 1;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (offsets[middle + 1]! > top) high = middle;
    else low = middle + 1;
  }
  const start = low;
  low = start;
  high = count;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (offsets[middle]! >= bottom) high = middle;
    else low = middle + 1;
  }
  return [start, Math.max(start + 1, low)];
}

/** Whether a scroller stands within the follow slack of its bottom. */
export function nearBottom(scrollHeight: number, scrollTop: number, clientHeight: number): boolean {
  return scrollHeight - scrollTop - clientHeight <= followSlackPx;
}

/** Where a scroller stood when the follow rule last looked. */
export interface ScrollPlace { top: number; height: number }

/**
 * Whether a list that keeps to its end goes on doing so after a scroll. A move up that leaves it short of the end, while its
 * content did not shrink, is the reader's own and ends the following at once — inside the slack too, or the next line that
 * comes puts the list back at its end under their fingers, again and again until they have gone further than the slack in
 * one go. Otherwise it follows while it stands within the slack of the end. (A bounce back from past the end, and a content
 * that shrank, are not the reader's move up.)
 */
export function followsAfterScroll(before: ScrollPlace | null, scrollHeight: number, scrollTop: number, clientHeight: number): boolean {
  const short = scrollHeight - scrollTop - clientHeight > 0.5;
  if (before && short && scrollTop < before.top - 0.5 && scrollHeight >= before.height - 0.5) return false;
  return nearBottom(scrollHeight, scrollTop, clientHeight);
}

/** MC-329: the first entry on screen and how far below the scroller's top it starts. */
export interface ScrollAnchor { id: string; offset: number }

/** MC-329: the anchor at `scrollTop`, the entries starting `bodyTop` below the scroller's top (the older entries' row). */
export function anchorAt(entries: readonly LogEntry[], offsets: Float64Array, bodyTop: number, scrollTop: number): ScrollAnchor | null {
  const count = Math.min(entries.length, offsets.length - 1);
  if (count <= 0) return null;
  const top = scrollTop - bodyTop;
  let low = 0, high = count - 1;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (offsets[middle + 1]! > top) high = middle;
    else low = middle + 1;
  }
  return { id: entries[low]!.id, offset: bodyTop + offsets[low]! - scrollTop };
}

/** MC-329: the scroll top that puts the anchor's entry where it stood, now that entries came or went before it; null when it is gone. */
export function anchoredTop(anchor: ScrollAnchor, entries: readonly LogEntry[], offsets: Float64Array, bodyTop: number): number | null {
  const index = entries.findIndex((entry) => entry.id === anchor.id);
  if (index < 0 || index >= offsets.length) return null;
  return Math.max(0, bodyTop + offsets[index]! - anchor.offset);
}

/** MC-329: within about a screen of the top, where older entries are asked for. */
export function nearTop(scrollTop: number, clientHeight: number): boolean {
  return clientHeight > 0 && scrollTop < clientHeight;
}

/**
 * MC-329: keeps the entry on screen in place when entries come or go before it (older ones loaded, a full window sliding) or a
 * report card leaves its row for a newer one (`cards`, the rows that hold one), for `holdMs` after such a change, as the new rows are measured too. It writes the scroll top only on a draw that moved the anchor's
 * entry (MC-333: what changed before it, not a new offsets table, so a delta that grows a later entry leaves the view alone); any
 * other draw, and every scroll, takes the anchor from where the view stands, so a scroll of the reader's own (momentum included,
 * its scroll event not yet dispatched) is never pulled back.
 */
export class AnchorKeeper {
  private anchor: ScrollAnchor | null = null;
  /** Where the anchor's entry started (from the content's top) when the anchor was taken. */
  private anchorTop = 0;
  private seen: { first: string | undefined; bodyTop: number; cards: string } | null = null;
  private holdUntil = 0;

  constructor(private readonly holdMs: number) {}

  /** After a draw: the scroll top to write, or null to leave it. */
  settle(entries: readonly LogEntry[], offsets: Float64Array, bodyTop: number, scrollTop: number, following: boolean, now: number, cards = ''): number | null {
    const first = entries[0]?.id;
    const seen = this.seen;
    if (seen && (seen.first !== first || seen.bodyTop !== bodyTop || seen.cards !== cards)) this.holdUntil = now + this.holdMs;
    this.seen = { first, bodyTop, cards };
    const anchor = this.anchor;
    if (seen && !following && anchor && now < this.holdUntil) {
      const index = entries.findIndex((entry) => entry.id === anchor.id);
      const at = index >= 0 && index < offsets.length ? bodyTop + offsets[index]! : null;
      if (at !== null && Math.abs(at - this.anchorTop) >= 1) {
        this.anchorTop = at;
        const top = Math.max(0, at - anchor.offset);
        return Math.abs(scrollTop - top) >= 1 ? top : null;
      }
    }
    this.take(entries, offsets, bodyTop, scrollTop);
    return null;
  }

  /** A scroll: the anchor is where the view now stands. */
  scrolled(entries: readonly LogEntry[], offsets: Float64Array, bodyTop: number, scrollTop: number): void {
    this.take(entries, offsets, bodyTop, scrollTop);
  }

  private take(entries: readonly LogEntry[], offsets: Float64Array, bodyTop: number, scrollTop: number): void {
    this.anchor = anchorAt(entries, offsets, bodyTop, scrollTop);
    if (this.anchor) this.anchorTop = scrollTop + this.anchor.offset;
  }
}
