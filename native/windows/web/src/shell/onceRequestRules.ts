// MC-446 / MC-447: a one-time request's two cards. The draft (bot_once.rs `draft_card`): its sentence, its facts (the end, how often,
// which computer, what it reads, where it tells), only the questions still open, its warnings, and 이대로 시작 / 고치기 / 취소. The
// waiting card (`waiting_card`), the same on the bot home and above the chat it was asked in: what it waits for, its last and next
// look, how it ended, the one result with its source, 이 부탁만 취소 and the way back to the question.
import { naturalWhen } from './botTime';

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

export type OnceGap =
  | { kind: 'url'; ask: string }
  | { kind: 'condition'; ask: string }
  | { kind: 'until'; ask: string }
  | { kind: 'confirmUntil'; ask: string; proposed: string };

export interface OnceDraftCard {
  id: string;
  handle: string;
  summary: string;
  facts: string[];
  gaps: OnceGap[];
  warnings: string[];
  /** The address cannot be checked at all (a sign-in, no list of posts): it does not start. */
  blocked: boolean;
  /** The address is being opened once to see whether it can be checked. */
  looking: boolean;
  url: string;
  keywords: string[];
}

export type OnceStatus = 'watching' | 'met' | 'cancelled' | 'expired' | 'unreachable' | 'paused';

export interface OnceResult {
  title: string;
  url?: string | null;
  source: string;
  at: string;
  hash: string;
  to: 'chat' | 'reports';
}

export interface OnceWaitingCard {
  id: string;
  key: string;
  status: OnceStatus;
  place: string;
  what: string;
  url: string;
  until?: string | null;
  untilWords: string;
  lastCheck?: string | null;
  nextCheck?: string | null;
  why?: string | null;
  question: string;
  entry?: string | null;
  pane: string;
  chatAlive: boolean;
  askedAt: string;
  result?: OnceResult | null;
}

export interface OnceView {
  drafts: OnceDraftCard[];
  waiting: OnceWaitingCard[];
}

/** What the person answers on a draft's card. */
export interface OnceAnswers {
  url?: string;
  /** `2026-12-18T18:00` from the time field. */
  until?: string;
  confirmUntil?: boolean;
  keywords?: string[];
  anyNew?: boolean;
}

export function isOnceView(value: unknown): value is OnceView {
  const view = value as OnceView | null;
  return !!view && Array.isArray(view.drafts) && Array.isArray(view.waiting);
}

export const onceStatusKeys: Record<OnceStatus, string> = {
  watching: 'botOnce.status.watching',
  met: 'botOnce.status.met',
  cancelled: 'botOnce.status.cancelled',
  expired: 'botOnce.status.expired',
  unreachable: 'botOnce.status.unreachable',
  paused: 'botOnce.status.paused',
};

export const onceStatusDots: Record<OnceStatus, string> = {
  watching: 'dot-run', met: 'dot-done', cancelled: 'dot-idle', expired: 'dot-wait', unreachable: 'dot-err', paused: 'dot-idle',
};

/** Whether the request still waits (and so may be cancelled). */
export function onceOpen(card: OnceWaitingCard): boolean {
  return card.status === 'watching' || card.status === 'unreachable' || card.status === 'paused';
}

/** The lines a waiting card says, in order: what it waits for, its looks or how it ended, and where its result went. */
export function onceLines(card: OnceWaitingCard, t: Translate, now: Date = new Date()): string[] {
  const when = (at?: string | null) => naturalWhen(at, t, now) ?? '';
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
    // MC-447: its watch is off for now (turned off, its bot asleep, 모두 멈춤): no look is said to come.
    case 'paused':
      lines.push(t('botOnce.wait.paused', { place: card.place, what: card.what }));
      lines.push(t('botOnce.wait.until', { until: card.untilWords }));
      break;
    case 'met':
      if (card.result) lines.push(t('botOnce.wait.met', { title: card.result.title }));
      if (card.result) lines.push(t(card.result.to === 'chat' ? 'botOnce.wait.toChat' : 'botOnce.wait.toReports'));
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

/** The answers the draft's form holds, as the host takes them: only what was asked. */
export function onceAnswers(card: OnceDraftCard, form: { url: string; until: string; words: string; anyNew: boolean; confirm: boolean }): OnceAnswers {
  const asked = (kind: OnceGap['kind']) => card.gaps.some((gap) => gap.kind === kind);
  const answers: OnceAnswers = {};
  if (asked('url') && form.url.trim()) answers.url = form.url.trim();
  if ((asked('until') || asked('confirmUntil')) && form.until) answers.until = form.until;
  if (asked('confirmUntil') && form.confirm) answers.confirmUntil = true;
  if (asked('condition')) {
    // MC-446: 새 글이면 모두, once ticked, is the answer: words typed before it (the box greys them out) are not sent.
    const words = form.words.split(/[,，、]/).map((w) => w.trim()).filter(Boolean);
    if (form.anyNew) answers.anyNew = true;
    else if (words.length > 0) answers.keywords = words;
  }
  return answers;
}

/** Whether every question the card asks has its answer in the form. */
export function onceAnswered(card: OnceDraftCard, form: { url: string; until: string; words: string; anyNew: boolean; confirm: boolean }): boolean {
  return card.gaps.every((gap) => {
    switch (gap.kind) {
      case 'url': return form.url.trim().length > 0;
      case 'until': return form.until.length > 0;
      case 'confirmUntil': return form.confirm || form.until.length > 0;
      case 'condition': return form.anyNew || form.words.trim().length > 0;
    }
  });
}

/** The proposed end (`2026-12-18 18:00`) as the time field's value (`2026-12-18T18:00`). */
export function fieldTime(proposed: string | undefined): string {
  return proposed ? proposed.replace(' ', 'T') : '';
}
