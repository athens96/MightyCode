import { t } from '@/lib/i18n';
import {
  PUSH_BUTTONS,
  PUSH_KINDS,
  waitKeyOf,
  type PushAsk,
  type PushButtons,
  type PushKind,
  type PushMessage,
} from '@/lib/push/message';

export const CHANNEL_ATTENTION = 'attention';
export const CHANNEL_WORK = 'work';
export const CHANNEL_LIVE = 'live';

const ATTENTION: readonly PushKind[] = ['permission', 'question', 'plan', 'budget'];

const KIND_COLOR: Record<PushKind, string> = {
  completed: '#08804A',
  failed: '#D42F22',
  permission: '#FFA81F',
  question: '#FFA81F',
  plan: '#FFA81F',
  signin: '#FFA81F',
  budget: '#D42F22',
};

const KIND_CATEGORY: Record<PushKind, 'msg' | 'status'> = {
  completed: 'status',
  failed: 'status',
  permission: 'msg',
  question: 'msg',
  plan: 'msg',
  signin: 'status',
  budget: 'status',
};

// Literal keys, so the locale checker sees every one in use.
const TITLE: Record<PushKind, string> = {
  completed: 'phone.push.title.completed',
  failed: 'phone.push.title.failed',
  permission: 'phone.push.title.permission',
  question: 'phone.push.title.question',
  plan: 'phone.push.title.plan',
  signin: 'phone.push.title.signin',
  budget: 'phone.push.title.budget',
};
const BODY: Record<PushKind, string> = {
  completed: 'phone.push.body.completed',
  failed: 'phone.push.body.failed',
  permission: 'phone.push.body.permission',
  question: 'phone.push.body.question',
  plan: 'phone.push.body.plan',
  signin: 'phone.push.body.signin',
  budget: 'phone.push.body.budget',
};

/** MC-569: a question's buttons: a choice by its place, or typed text. */
export const ASK_ACTIONS = ['option0', 'option1', 'option2', 'answerText'] as const;
export type AskAction = (typeof ASK_ACTIONS)[number];

export function isAskAction(action: unknown): action is AskAction {
  return ASK_ACTIONS.includes(action as AskAction);
}

export type PushAction = 'allow' | 'deny' | 'once' | 'always' | AskAction;

/** What a notification carries for its tap and its buttons (all strings: Android extras). */
export interface PushNotificationData {
  storageId: string;
  sessionId: string;
  kind: PushKind;
  requestId?: string;
  runId?: string;
  buttons?: PushButtons;
}

export interface PushNotificationSpec {
  id: string;
  title: string;
  body: string;
  subText: string;
  channelId: string;
  actions: Array<{ id: PushAction; title: string }>;
  data: Record<string, string>;
}

/** Android visual & grouping polish metadata for organizing push notifications cleanly. */
export interface NotificationVisualMeta {
  color: string;
  groupId: string;
  sortKey: string;
  category: 'msg' | 'status';
  timestamp?: number;
}

export function channelName(id: string): string {
  if (id === CHANNEL_ATTENTION) return t('phone.push.channel.attention');
  if (id === CHANNEL_LIVE) return t('phone.push.channel.live');
  return t('phone.push.channel.work');
}

export function channelDescription(id: string): string {
  if (id === CHANNEL_LIVE) return t('phone.push.channel.liveDescription');
  return '';
}

export function notificationVisualMeta(
  kind: PushKind,
  storageId: string,
  sessionId: string,
  at?: string,
): NotificationVisualMeta {
  const tier = ATTENTION.includes(kind) ? '0' : '2';
  const parsedAt = at ? Date.parse(at) : Number.NaN;
  const meta: NotificationVisualMeta = {
    color: KIND_COLOR[kind],
    groupId: `mightycode:host:${storageId}`,
    sortKey: `${tier}-${sessionId}`,
    category: KIND_CATEGORY[kind],
  };
  if (Number.isFinite(parsedAt) && parsedAt > 0) meta.timestamp = parsedAt;
  return meta;
}

export function actionsFor(buttons: PushButtons | undefined): Array<{ id: PushAction; title: string }> {
  switch (buttons) {
    case 'claude':
      return [{ id: 'allow', title: t('permission.allow') }, { id: 'deny', title: t('permission.deny') }];
    case 'antigravity':
      return [
        { id: 'once', title: t('permission.allowOnce') },
        { id: 'always', title: t('antigravity.permission.allowAlways') },
        { id: 'deny', title: t('antigravity.permission.deny') },
      ];
    case 'antigravityOnce':
      return [{ id: 'once', title: t('permission.allowOnce') }, { id: 'deny', title: t('antigravity.permission.deny') }];
    default:
      return [];
  }
}

/**
 * MC-569: a question's buttons, at most three as Android shows: up to two choices and 직접 쓰기, three choices, or the first two of
 * more (the app has the rest).
 */
export function askActionsFor(ask: Pick<PushAsk, 'options' | 'count'> | undefined): Array<{ id: AskAction; title: string }> {
  if (ask === undefined) return [];
  const write = { id: 'answerText' as const, title: t('phone.push.action.answerText') };
  const shown = ask.count > 3 ? 2 : ask.count;
  const options = ask.options.slice(0, shown).map((title, i) => ({ id: ASK_ACTIONS[i]!, title }));
  return ask.count <= 2 ? [...options, write] : options;
}

export function notificationFor(message: PushMessage, storageId: string, handle: string): PushNotificationSpec {
  const attention = ATTENTION.includes(message.kind);
  const data: Record<string, string> = { storageId, sessionId: message.sessionId, kind: message.kind };
  if (message.permission) {
    data['requestId'] = message.permission.requestId;
    data['runId'] = message.permission.runId;
    data['buttons'] = message.permission.buttons;
  }
  if (message.ask) {
    data['requestId'] = message.ask.requestId;
    data['runId'] = message.ask.runId;
  }
  // MC-582: when the computer asked, to tell whether its list of what waits is newer (`clearAnsweredNotifications`).
  if (waitKeyOf(message.id) !== undefined) data['at'] = message.at;
  return {
    id: attention ? `${handle}:${message.id}` : `${handle}:${message.sessionId}:status`,
    title: t(TITLE[message.kind], { title: message.title }),
    body: message.summary !== '' ? message.summary : t(BODY[message.kind]),
    subText: message.workspace !== '' ? `${message.hostName} · ${message.workspace}` : message.hostName,
    channelId: attention ? CHANNEL_ATTENTION : CHANNEL_WORK,
    actions: message.kind === 'permission' ? actionsFor(message.permission?.buttons) : askActionsFor(message.ask),
    data,
  };
}

export function notificationData(data: Record<string, unknown> | undefined): PushNotificationData | null {
  if (!data) return null;
  const { storageId, sessionId, kind, requestId, runId, buttons } = data;
  if (typeof storageId !== 'string' || typeof sessionId !== 'string' || !PUSH_KINDS.includes(kind as PushKind)) return null;
  const parsed: PushNotificationData = { storageId, sessionId, kind: kind as PushKind };
  if (typeof requestId === 'string') parsed.requestId = requestId;
  if (typeof runId === 'string') parsed.runId = runId;
  if (PUSH_BUTTONS.includes(buttons as PushButtons)) parsed.buttons = buttons as PushButtons;
  return parsed;
}

/** MC-107: the session id of a host's push about an approval waiting, and of a bot report with no pane: no pane to open. */
export const BOT_APPROVAL_PUSH = 'bot-approval';
export const BOT_REPORT_PUSH = 'bot-report';
/** GitHub #101: the desktop's disk is low: the push opens its disk cleanup screen. */
export const DISK_CLEANUP_PUSH = 'disk-cleanup';

/** MC-393: a new browser waits to be allowed: the push opens its card. */
export const WEB_APPROVAL_PUSH = 'web-approval';

export function notificationPath(data: PushNotificationData): string {
  if (data.kind === 'budget' || data.sessionId === 'budget') {
    return `/host/${encodeURIComponent(data.storageId)}`;
  }
  // MC-107: an approval opens the 봇 tab with 승인 대기 on top (decided there, never from the shade); a report, 봇 알림.
  if (data.sessionId === BOT_APPROVAL_PUSH) return '/bots?view=bots';
  if (data.sessionId === BOT_REPORT_PUSH) return '/bots?view=reports';
  if (data.sessionId === DISK_CLEANUP_PUSH) return `/host/${encodeURIComponent(data.storageId)}/disk-cleanup`;
  if (data.sessionId === WEB_APPROVAL_PUSH) return `/host/${encodeURIComponent(data.storageId)}/web-approval`;
  return `/host/${encodeURIComponent(data.storageId)}/session/${encodeURIComponent(data.sessionId)}`;
}

export function sessionPath(data: PushNotificationData): string {
  return notificationPath(data);
}

export type PushOutcome = 'allowed' | 'denied' | 'answered' | 'already' | 'locked' | 'failed';

const OUTCOME: Record<PushOutcome, string> = {
  allowed: 'phone.push.outcome.allowed',
  denied: 'phone.push.outcome.denied',
  answered: 'phone.push.outcome.answered',
  already: 'phone.push.outcome.already',
  locked: 'phone.push.outcome.locked',
  failed: 'phone.push.outcome.failed',
};

export function outcomeUpdate(outcome: PushOutcome): { body: string; keepActions: boolean; opensApp: boolean } {
  return { body: t(OUTCOME[outcome]), keepActions: outcome === 'locked', opensApp: outcome === 'failed' };
}
