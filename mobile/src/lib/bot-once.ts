// MC-492: a bot's one-time requests on the phone, by the desktop's rules (native/windows/web/src/shell/onceRequestRules.ts): the
// draft its chat waits to have confirmed (nothing is watched until 이대로 시작) and its requests with how each stands, their last
// and next look, how they ended and 이 부탁만 취소 while one still waits. The phone answers only the proposed end's yes; an
// address, an end or the words to look for are answered in the chat, and the bot shows the card again. Pure.
import type { MobileOnceDraft, MobileOnceGap, MobileOnceRequest, OnceStatus } from '@/api/types';
import type { Tone } from '@/lib/status-tone';

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

/** The status word under the desktop's own keys, literal so the locale checker sees each one. */
export const ONCE_STATUS_KEYS: Record<OnceStatus, string> = {
  watching: 'botOnce.status.watching',
  met: 'botOnce.status.met',
  cancelled: 'botOnce.status.cancelled',
  expired: 'botOnce.status.expired',
  unreachable: 'botOnce.status.unreachable',
  paused: 'botOnce.status.paused',
};

/** The dot's tone, as the desktop's (`onceStatusDots`). */
export const ONCE_STATUS_TONES: Record<OnceStatus, Tone> = {
  watching: 'run',
  met: 'done',
  cancelled: 'idle',
  expired: 'wait',
  unreachable: 'err',
  paused: 'idle',
};

/** Whether the request still waits (and so may be cancelled). */
export function onceOpen(card: Pick<MobileOnceRequest, 'status'>): boolean {
  return card.status === 'watching' || card.status === 'unreachable' || card.status === 'paused';
}

/** The lines a request's card says, in order: what it waits for, its looks or how it ended, and where its result went; `when` says
 *  a time as a person would (lib/bots.ts `timeWords`). */
export function onceLines(card: MobileOnceRequest, t: Translate, when: (at: string) => string): string[] {
  const lines: string[] = [];
  switch (card.status) {
    case 'watching':
    case 'unreachable':
      lines.push(t('botOnce.wait.watching', { place: card.place, what: card.what }));
      if (card.status === 'unreachable' && card.why) lines.push(t('botOnce.wait.unreachable', { why: card.why }));
      if (card.lastCheck && card.nextCheck) lines.push(t('botOnce.wait.checked', { last: when(card.lastCheck), next: when(card.nextCheck) }));
      else if (card.nextCheck) lines.push(t('botOnce.wait.first', { next: when(card.nextCheck) }));
      lines.push(t('botOnce.wait.until', { until: card.untilWords }));
      break;
    case 'paused':
      lines.push(t('botOnce.wait.paused', { place: card.place, what: card.what }));
      lines.push(t('botOnce.wait.until', { until: card.untilWords }));
      break;
    case 'met':
      if (card.result) {
        lines.push(t('botOnce.wait.met', { title: card.result.title }));
        lines.push(t(card.result.to === 'chat' ? 'botOnce.wait.toChat' : 'botOnce.wait.toReports'));
      }
      break;
    case 'expired':
      lines.push(t('botOnce.wait.expired', { until: card.untilWords }));
      break;
    case 'cancelled':
      lines.push(t('botOnce.wait.cancelledNote'));
      break;
  }
  return lines;
}

/** The questions the phone cannot answer on the card (all but the proposed end's yes): they are answered in the chat. */
export function chatGaps(draft: Pick<MobileOnceDraft, 'gaps'>): MobileOnceGap[] {
  return draft.gaps.filter((gap) => gap.kind !== 'confirmUntil');
}

/** Whether 이대로 시작 can be pressed: the address can be checked and is not being looked at, nothing is left for the chat, and a
 *  proposed end is confirmed. The host refuses anything else too. */
export function canStartOnce(draft: MobileOnceDraft, confirmed: boolean): boolean {
  if (draft.blocked || draft.looking || chatGaps(draft).length > 0) return false;
  return confirmed || !draft.gaps.some((gap) => gap.kind === 'confirmUntil');
}

function record(value: unknown): Record<string, unknown> | undefined {
  return value !== null && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : undefined;
}

function text(value: unknown): string | undefined {
  return typeof value === 'string' ? value : undefined;
}

function strings(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string' && item.length > 0) : [];
}

const STATUSES = new Set<string>(Object.keys(ONCE_STATUS_KEYS));
const GAPS = new Set<string>(['url', 'condition', 'until', 'confirmUntil']);
const http = (url: string | undefined) => (url && /^https?:\/\//i.test(url) ? url : undefined);

/** One request of the host's `once`, read defensively: anything malformed is dropped rather than drawn. */
export function parseOnceRequest(value: unknown): MobileOnceRequest | undefined {
  const raw = record(value);
  const key = text(raw?.key);
  const status = text(raw?.status);
  if (!raw || !key || !status || !STATUSES.has(status)) return undefined;
  const card: MobileOnceRequest = {
    key,
    status: status as OnceStatus,
    place: text(raw.place) ?? '',
    what: text(raw.what) ?? '',
    untilWords: text(raw.untilWords) ?? '',
  };
  for (const name of ['lastCheck', 'nextCheck', 'why', 'question'] as const) {
    const words = text(raw[name]);
    if (words) card[name] = words;
  }
  // The chat it was asked in, only while it is there (the desktop's way back to the question).
  const pane = text(raw.pane);
  if (pane && raw.chatAlive === true) card.pane = pane;
  const result = record(raw.result);
  const title = text(result?.title);
  if (result && title) {
    const url = http(text(result.url));
    card.result = { title, to: result.to === 'chat' ? 'chat' : 'reports', ...(url ? { url } : {}) };
  }
  return card;
}

/** The host's `onceDraft`, read defensively; undefined when there is none or it is unreadable. */
export function parseOnceDraft(value: unknown): MobileOnceDraft | undefined {
  const raw = record(value);
  const id = text(raw?.id);
  const summary = text(raw?.summary);
  if (!raw || !id || !summary) return undefined;
  const gaps = (Array.isArray(raw.gaps) ? raw.gaps : []).flatMap((item): MobileOnceGap[] => {
    const gap = record(item);
    const kind = text(gap?.kind);
    const ask = text(gap?.ask);
    if (!gap || !kind || !GAPS.has(kind) || !ask) return [];
    const proposed = text(gap.proposed);
    return [{ kind: kind as MobileOnceGap['kind'], ask, ...(proposed ? { proposed } : {}) }];
  });
  return {
    id,
    summary,
    facts: strings(raw.facts),
    gaps,
    warnings: strings(raw.warnings),
    blocked: raw.blocked === true,
    looking: raw.looking === true,
  };
}

/** The words 고치기 puts in the chat's box (the desktop's), for the person to say what to change. */
export function fixPrompt(draft: Pick<MobileOnceDraft, 'summary'>, t: Translate): string {
  return t('botOnce.fix.prompt', { summary: draft.summary });
}

/** 고치기 pressed outside the chat: the words wait for the chat of `pane` to open and fill its box once. */
const pendingFills = new Map<string, string>();

export function askFill(pane: string, words: string): void {
  pendingFills.set(pane, words);
}

export function takeFill(pane: string): string | undefined {
  const words = pendingFills.get(pane);
  pendingFills.delete(pane);
  return words;
}
