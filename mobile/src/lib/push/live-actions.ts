import { Platform } from 'react-native';
import notifee from 'react-native-notify-kit';

import { t } from '@/lib/i18n';
import { answerFromNotification, answerQuestion, askChoice, type AskChoice, type PermissionBody } from '@/lib/push/actions';
import { isDeviceLocked } from '@/lib/push/device-lock';
import { withHostClient } from '@/lib/push/host-lease';
import { listenForLiveActivityActions, noteLiveActivityTask } from '@/lib/push/live-activity';
import type { LiveActionId } from '@/lib/push/live-progress';
import { showNativeLiveOutcome } from '@/lib/push/live-progress-native';
import { PUSH_BUTTONS, type PushButtons } from '@/lib/push/message';
import { ASK_ACTIONS, isAskAction, notificationData, outcomeUpdate, type PushAction, type PushOutcome } from '@/lib/push/notification';

/**
 * MC-285: the headless task a live card's button runs (registered in index.js). The native receiver handles 멈추기 and 취소 on
 * the card itself and starts this task for the rest: the answer, the confirmed stop and the retry go to the host on the pairing
 * the card was shown for, and the card then says what happened.
 */
export const LIVE_ACTION_TASK = 'MightyLiveProgressAction';

/** A button's answer, the tunnel included. */
const ACTION_TIMEOUT_MS = 15_000;

/** What the receiver passes: the card and its button, and ids of what it acts on (never a secret). */
export interface LiveActionEvent {
  cardId: string;
  tag: string;
  action: LiveActionId;
  storageId: string;
  sessionId: string;
  requestId?: string;
  runId?: string;
  buttons?: PushButtons;
  /** What was typed after 직접 쓰기. */
  text?: string;
}

export type LiveOutcome = PushOutcome | 'stopped' | 'retrySent' | 'sendFailed';

export interface LiveActionDeps {
  isDeviceLocked(): boolean;
  respond(storageId: string, sessionId: string, body: PermissionBody): Promise<void>;
  stillPending(storageId: string, sessionId: string, requestId: string, runId?: string): Promise<boolean>;
  answer(storageId: string, request: { sessionId: string; requestId: string; runId?: string }, choice: AskChoice): Promise<PushOutcome>;
  stop(storageId: string, sessionId: string): Promise<void>;
  submit(storageId: string, sessionId: string, text: string): Promise<void>;
}

const ANSWERS: readonly string[] = ['allow', 'deny', 'once', 'always', ...ASK_ACTIONS];
const ACTIONS: readonly string[] = [...ANSWERS, 'stop', 'stopConfirm', 'stopCancel', 'retry', 'open', 'result', 'next'];

function text(value: unknown): string | undefined {
  return typeof value === 'string' && value !== '' ? value : undefined;
}

/** The task's data, or null when it is not a live card button's. */
export function parseLiveActionEvent(data: unknown): LiveActionEvent | null {
  if (typeof data !== 'object' || data === null) return null;
  const d = data as Record<string, unknown>;
  const cardId = text(d['cardId']);
  const storageId = text(d['storageId']);
  const sessionId = text(d['sessionId']);
  const action = d['action'];
  if (!cardId || !storageId || !sessionId || typeof action !== 'string' || !ACTIONS.includes(action)) return null;
  const event: LiveActionEvent = {
    cardId,
    tag: text(d['tag']) ?? 'mighty-live',
    action: action as LiveActionId,
    storageId,
    sessionId,
  };
  const requestId = text(d['requestId']);
  const runId = text(d['runId']);
  const buttons = d['buttons'];
  if (requestId) event.requestId = requestId;
  if (runId) event.runId = runId;
  const typed = text(d['text']);
  if (typed) event.text = typed;
  if (PUSH_BUTTONS.includes(buttons as PushButtons)) event.buttons = buttons as PushButtons;
  return event;
}

/**
 * Does what the button asks; null for a button with nothing to send (멈추기, 취소, 열기 are the card's own). Nothing is sent
 * while the phone is locked, as with the permission notification's buttons.
 */
export async function performLiveAction(deps: LiveActionDeps, event: LiveActionEvent): Promise<LiveOutcome | null> {
  if (isAskAction(event.action)) {
    const choice = askChoice(event.action, event.text);
    if (event.requestId === undefined || choice === null) return 'failed';
    if (deps.isDeviceLocked()) return 'locked';
    try {
      const { requestId, runId, sessionId } = event;
      return await deps.answer(event.storageId, { sessionId, requestId, ...(runId !== undefined && { runId }) }, choice);
    } catch {
      return 'failed';
    }
  }
  if (ANSWERS.includes(event.action)) {
    return answerFromNotification(
      {
        isDeviceLocked: deps.isDeviceLocked,
        respond: deps.respond,
        stillPending: (storageId, sessionId, requestId) => deps.stillPending(storageId, sessionId, requestId, event.runId),
      },
      {
        storageId: event.storageId,
        sessionId: event.sessionId,
        kind: 'permission',
        ...(event.requestId !== undefined && { requestId: event.requestId }),
        ...(event.runId !== undefined && { runId: event.runId }),
        ...(event.buttons !== undefined && { buttons: event.buttons }),
      },
      event.action as PushAction,
    );
  }
  if (event.action !== 'stopConfirm' && event.action !== 'retry') return null;
  if (deps.isDeviceLocked()) return 'locked';
  try {
    if (event.action === 'stopConfirm') {
      await deps.stop(event.storageId, event.sessionId);
      return 'stopped';
    }
    await deps.submit(event.storageId, event.sessionId, t('phone.push.retryPrompt'));
    return 'retrySent';
  } catch {
    return 'sendFailed';
  }
}

/** What the card says after a button, and whether its buttons stay (only when the phone was locked). */
export function liveOutcomeUpdate(outcome: LiveOutcome): { body: string; keepActions: boolean } {
  switch (outcome) {
    case 'stopped':
      return { body: t('phone.push.outcome.stopped'), keepActions: false };
    case 'retrySent':
      return { body: t('phone.push.outcome.retrySent'), keepActions: false };
    case 'sendFailed':
      return { body: t('phone.push.outcome.sendFailed'), keepActions: false };
    default:
      return outcomeUpdate(outcome);
  }
}

const hostDeps: LiveActionDeps = {
  isDeviceLocked,
  respond: (storageId, sessionId, body) =>
    withHostClient(
      storageId,
      async (client, signal) => {
        await client.respondPermission(sessionId, body, signal);
      },
      ACTION_TIMEOUT_MS,
    ),
  stillPending: (storageId, sessionId, requestId, runId) =>
    withHostClient(
      storageId,
      async (client, signal) =>
        (await client.session(sessionId, { signal })).permissions.some(
          (permission) => permission.id === requestId && (runId === undefined || permission.runId === runId),
        ),
      ACTION_TIMEOUT_MS,
    ),
  answer: (storageId, request, choice) =>
    withHostClient(storageId, (client, signal) => answerQuestion(client, request, choice, signal), ACTION_TIMEOUT_MS),
  stop: (storageId, sessionId) =>
    withHostClient(
      storageId,
      async (client, signal) => {
        await client.stop(sessionId, signal);
      },
      ACTION_TIMEOUT_MS,
    ),
  submit: (storageId, sessionId, prompt) =>
    withHostClient(
      storageId,
      async (client, signal) => {
        await client.submit(sessionId, prompt, undefined, signal);
      },
      ACTION_TIMEOUT_MS,
    ),
};

/**
 * The permission notification about the same request shows the answer too, so neither keeps buttons for a request already
 * answered (the plain HTML escaping of runtime's `plainBody` is not needed: outcome texts have no markup).
 */
async function settleAttentionNotifications(event: LiveActionEvent, body: string): Promise<void> {
  const list = (notifee as unknown as { getDisplayedNotifications?: () => Promise<Array<{ notification?: unknown }>> })
    .getDisplayedNotifications;
  if (typeof list !== 'function' || event.requestId === undefined) return;
  const shown = await list.call(notifee);
  for (const entry of shown) {
    const notification = entry.notification as Parameters<typeof notifee.displayNotification>[0] | undefined;
    const data = notificationData(notification?.data as Record<string, unknown> | undefined);
    if (!notification || data === null || data.storageId !== event.storageId || data.requestId !== event.requestId) continue;
    // iOS: the alert's buttons come from its category, so the note drops the category and replaces the alert quietly.
    const { categoryId: _category, ...ios } = notification.ios ?? {};
    await notifee.displayNotification({
      ...notification,
      body,
      android: { ...notification.android, onlyAlertOnce: true, actions: [] },
      ...(notification.ios ? { ios: { ...ios, interruptionLevel: 'passive' as const } } : {}),
    });
  }
}

/** The headless task: never throws (a task that rejects only logs), the card always ends up saying something. */
export async function runLiveCardAction(data: unknown, deps: LiveActionDeps = hostDeps): Promise<void> {
  const event = parseLiveActionEvent(data);
  if (event === null) return;
  let outcome: LiveOutcome | null;
  try {
    outcome = await performLiveAction(deps, event);
  } catch {
    outcome = 'sendFailed';
  }
  if (outcome === null) return;
  const update = liveOutcomeUpdate(outcome);
  // An answer is said only on the card that asked: the computer may have taken it down by now, and the run drawn a new one.
  showNativeLiveOutcome(event.cardId, event.tag, update.body, update.keepActions, ANSWERS.includes(event.action) ? event.requestId : undefined);
  if (ANSWERS.includes(event.action) && outcome !== 'locked') {
    try {
      await settleAttentionNotifications(event, update.body);
    } catch {
      // The answer stands; only the other notification's note is missing.
    }
  }
}

/**
 * iOS asks for the unlock before it runs a Live Activity button (`requiresAuthentication`), and in the background the
 * app-state check (device-lock.ts) would always read "locked".
 */
const activityDeps: LiveActionDeps = { ...hostDeps, isDeviceLocked: () => false };

/**
 * MC-307: an answer button on the iPhone's Live Activity (iOS 17+). The task says "보내는 중…" while the answer goes to the
 * host on the pairing it was shown for, then what happened, as the Android card does (`runLiveCardAction`).
 */
export async function runLiveActivityAction(data: unknown, deps: LiveActionDeps = activityDeps): Promise<void> {
  const event = parseLiveActionEvent(data);
  if (event === null || !ANSWERS.includes(event.action)) return;
  await noteLiveActivityTask(event.cardId, t('phone.push.outcome.sending'), 'busy', event.requestId);
  let outcome: LiveOutcome | null;
  try {
    outcome = await performLiveAction(deps, event);
  } catch {
    outcome = 'sendFailed';
  }
  if (outcome === null) return;
  const update = liveOutcomeUpdate(outcome);
  await noteLiveActivityTask(event.cardId, update.body, update.keepActions ? 'keep' : 'done', event.requestId);
  if (outcome === 'locked') return;
  try {
    await settleAttentionNotifications(event, update.body);
  } catch {
    // The answer stands; only the other notification's note is missing.
  }
}

/** Registered in index.js, so a button that woke the app in the background is heard before anything mounts. */
export function listenForLiveCardActions(): () => void {
  if (Platform.OS !== 'ios') return () => undefined;
  return listenForLiveActivityActions(runLiveActivityAction);
}
