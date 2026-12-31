import {
  getMessaging,
  getToken,
  onMessage,
  onTokenRefresh,
  setAutoInitEnabled,
} from '@react-native-firebase/messaging';
import * as SecureStore from 'expo-secure-store';
import { AppState, PermissionsAndroid, Platform } from 'react-native';
import notifee, {
  AndroidImportance,
  AndroidVisibility,
  EventType,
  type AndroidCategory,
  type Event,
  type Notification,
} from 'react-native-notify-kit';

import { ApiError, type MobileClient } from '@/api/client';
import type { MobileState } from '@/api/types';
import { toBase64 } from '@/api/relay/crypto';
import { hasCapability, parseCapabilities } from '@/lib/capabilities';
import { setSecretItem } from '@/lib/host-secrets';
import { answerFromNotification, answerQuestion, askChoice } from '@/lib/push/actions';
import { t } from '@/lib/i18n';
import { isDeviceLocked } from '@/lib/push/device-lock';
import { loadedHosts, withHostClient } from '@/lib/push/host-lease';
import { ensureIosCategories, IOS_QUESTION_CATEGORY, iosCategoryFor } from '@/lib/push/ios-categories';
import {
  endAllLiveActivities,
  endLiveActivity,
  isLiveActivitySupported,
  listenForLiveActivityToken,
  liveActivityRemoteTexts,
  noteLiveActivityTask,
  redrawLiveActivity,
  setLiveActivityRemote,
  showLiveActivity,
  type LiveActivityRemoteKey,
} from '@/lib/push/live-activity';
import {
  buildLiveProgressSpec,
  buildSettledProgressSpec,
  isPane,
  LIVE_NOTIFICATION_TAG,
  liveSlotId,
  toNativeLiveProgressPayload,
  type LiveProgressSpec,
  type LiveSessionMemory,
} from '@/lib/push/live-progress';
import {
  cancelAllNativeLiveProgress,
  cancelNativeLiveProgress,
  ensureLiveProgressChannel,
  isLiveProgressNativeSupported,
  nativeAskingCards,
  setNativeCardLayout,
  showNativeLiveOutcome,
  showNativeLiveProgress,
} from '@/lib/push/live-progress-native';
import { liveProgressSettings, type LiveCardLayout } from '@/lib/push/live-progress-settings';
import {
  parseAnyPushMessage,
  PUSH_LIVE_ACTIVITY_KIND,
  PUSH_PROGRESS_KIND,
  PUSH_RESOLVED_KIND,
  REQUEST_PREFIX,
  requestOf,
  waitKeyOf,
  waitsForAnswer,
  type LivePushMessage,
  type PushMessage,
  type RegisterKind,
} from '@/lib/push/message';
import {
  actionsFor,
  CHANNEL_ATTENTION,
  CHANNEL_LIVE,
  CHANNEL_WORK,
  channelDescription,
  channelName,
  isAskAction,
  notificationData,
  notificationFor,
  notificationPath,
  notificationVisualMeta,
  outcomeUpdate,
  type PushAction,
  type PushNotificationData,
  type PushOutcome,
  type PushNotificationSpec,
} from '@/lib/push/notification';
import { findHostByHandle, globalPushFetch, readPushHandle, syncHostPush } from '@/lib/push/registry';
import { SeenPushIds, isFreshPushTimestamp, openPush, pushKey } from '@/lib/push/seal';
import { enabledKinds, pushSettings } from '@/lib/push/settings';
import { createViewingReporter } from '@/lib/push/viewing';
import { workspaceMute } from '@/lib/push/workspace-mute';

const ASKED_KEY = 'mightyclaude.push.asked.v1';
/** Quick switch flips and host changes within this long send one registration. */
export const SYNC_DEBOUNCE_MS = 1_000;
/** The first retry after a host or its relay could not be reached (429, 503, offline); it doubles each time. */
export const SYNC_RETRY_MS = 30_000;
/** Retries after one sync before waiting for the next start, switch, host or token change. */
export const SYNC_RETRIES = 5;
/** One host's sync: the tunnel, `info`, up to two relay calls and the registration. */
const SYNC_TIMEOUT_MS = 30_000;
/** A notification button's answer, the tunnel included. */
const RESPOND_TIMEOUT_MS = 15_000;
/** A tap can arrive both as an event and as the app's initial notification; the second is ignored. */
const OPEN_DEDUPE_MS = 5_000;

/**
 * Hidden on a secure lock screen when the user chose to hide sensitive content there: Android
 * then shows only the app's name. Titles and summaries quote the user's work, so they are never
 * PUBLIC; the user's own lock-screen choice decides.
 */
const VISIBILITY = AndroidVisibility.PRIVATE;
/** Numeric value of `AndroidImportance.LOW` (2), safe even when a test mocks only DEFAULT/HIGH. */
const IMPORTANCE_LOW = ((AndroidImportance as unknown as Record<string, number>)['LOW'] ?? 2) as AndroidImportance;
/** Numeric value of `AndroidGroupAlertBehavior.CHILDREN` (2). */
const GROUP_ALERT_CHILDREN = 2;

let lastEnsuredChannelKey: string | null = null;
let ensuringChannels: { key: string; promise: Promise<void> } | null = null;

export async function ensureChannels(): Promise<void> {
  const nativeSupported = Platform.OS === 'android' && isLiveProgressNativeSupported();
  const attentionName = channelName(CHANNEL_ATTENTION);
  const workName = channelName(CHANNEL_WORK);
  const liveName = channelName(CHANNEL_LIVE);
  const liveDesc = channelDescription(CHANNEL_LIVE);
  const key = JSON.stringify([nativeSupported, attentionName, workName, liveName, liveDesc]);
  if (lastEnsuredChannelKey === key) return;
  if (ensuringChannels !== null && ensuringChannels.key === key) {
    return ensuringChannels.promise;
  }
  const run = (async () => {
    await notifee.createChannel({
      id: CHANNEL_ATTENTION,
      name: attentionName,
      importance: AndroidImportance.HIGH,
      visibility: VISIBILITY,
    });
    await notifee.createChannel({
      id: CHANNEL_WORK,
      name: workName,
      importance: AndroidImportance.DEFAULT,
      visibility: VISIBILITY,
    });
    await notifee.createChannel({
      id: CHANNEL_LIVE,
      name: liveName,
      description: liveDesc,
      importance: IMPORTANCE_LOW,
      visibility: VISIBILITY,
      badge: false,
      vibration: false,
      lights: false,
    });
    if (nativeSupported) {
      ensureLiveProgressChannel(CHANNEL_LIVE, liveName, liveDesc, 2);
      ensureLiveProgressChannel(CHANNEL_WORK, workName, '', 3);
    }
    lastEnsuredChannelKey = key;
  })();
  ensuringChannels = { key, promise: run };
  try {
    await run;
  } finally {
    if (ensuringChannels?.promise === run) ensuringChannels = null;
  }
}

/**
 * Android's notification library reads texts as HTML (`fix <Row>` must show as written);
 * iOS `UNMutableNotificationContent` displays plain text verbatim.
 */
export function plainText(text: string): string {
  if (Platform.OS !== 'android') return text;
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/** A body as written: HTML-escaped with `<br>` on Android, plain `\n` line breaks on iOS. */
export function plainBody(text: string): string {
  if (Platform.OS !== 'android') return text.replace(/\r\n/g, '\n');
  return plainText(text).replace(/\r?\n/g, '<br>');
}

function toNotification(spec: PushNotificationSpec, message?: Pick<PushMessage, 'kind' | 'sessionId' | 'at'>): Notification {
  const storageId = spec.data['storageId'];
  // iOS shows a permission alert's buttons from its category (lib/push/ios-categories.ts).
  const categoryId =
    Platform.OS !== 'ios' || spec.actions.length === 0
      ? undefined
      : spec.data['kind'] === 'question'
        ? spec.actions.some((action) => action.id === 'answerText') ? IOS_QUESTION_CATEGORY : undefined
        : iosCategoryFor(spec.data['buttons']);
  const visual =
    message && storageId
      ? notificationVisualMeta(message.kind, storageId, message.sessionId, message.at)
      : undefined;
  return {
    id: spec.id,
    title: plainText(spec.title),
    // Android shows `subtitle` as the sub-text next to the app name: the host and workspace.
    subtitle: plainText(spec.subText),
    body: plainBody(spec.body),
    data: spec.data,
    ...(categoryId !== undefined ? { ios: { categoryId } } : {}),
    android: {
      channelId: spec.channelId,
      visibility: VISIBILITY,
      ...(visual
        ? {
            color: visual.color,
            groupId: visual.groupId,
            groupAlertBehavior: GROUP_ALERT_CHILDREN,
            sortKey: visual.sortKey,
            category: visual.category as AndroidCategory,
            ...(visual.timestamp !== undefined ? { timestamp: visual.timestamp, showTimestamp: true } : {}),
          }
        : {}),
      autoCancel: true,
      pressAction: { id: 'default', launchActivity: 'default' },
      actions: spec.actions.map((action) => ({
        title: action.title,
        pressAction: { id: action.id },
        ...(action.id === 'answerText' ? { input: true } : {}),
      })),
    },
  };
}

/** Fallback Notifee representation of a `LiveProgressSpec` when the native Android module is absent. */
export function liveProgressToNotification(spec: LiveProgressSpec): Notification {
  return {
    id: spec.id,
    title: plainText(`${spec.statusLine} · ${spec.progressText}`),
    subtitle: plainText(spec.subText),
    body: plainBody(spec.contentLine),
    data: spec.data,
    android: {
      channelId: spec.channelId,
      tag: spec.tag,
      visibility: VISIBILITY,
      color: spec.accentColor,
      groupId: spec.groupId,
      groupAlertBehavior: GROUP_ALERT_CHILDREN,
      sortKey: spec.sortKey,
      category: 'progress' as AndroidCategory,
      ongoing: spec.ongoing,
      onlyAlertOnce: spec.onlyAlertOnce,
      autoCancel: spec.autoCancel,
      ...(spec.ongoing && spec.timeoutAfterMs > 0 ? { timeoutAfter: spec.timeoutAfterMs } : {}),
      progress: {
        max: 100,
        current: spec.percent,
        indeterminate: spec.indeterminate && spec.percent <= 0,
      },
      ...(spec.startedAtMs !== undefined
        ? {
            timestamp: spec.startedAtMs,
            showTimestamp: true,
            showChronometer: spec.ongoing && spec.phase !== 'waiting',
          }
        : {}),
      pressAction: { id: 'default', launchActivity: 'default' },
    },
  };
}

async function cancelNotifeeSafe(id: string, tag?: string): Promise<void> {
  const fn = (notifee as unknown as { cancelNotification?: (id: string, tag?: string) => Promise<void> })
    .cancelNotification;
  if (typeof fn !== 'function') return;
  try {
    await fn.call(notifee, id, tag);
  } catch {
    // Best-effort cleanup.
  }
}

/**
 * Displays a live progress card via native Android Uber/ProgressStyle module, else Notifee progress bar. An iPhone shows
 * it as a Live Activity when it can (MC-286), never as notifications: each update would be a new banner.
 */
export async function displayLiveProgress(spec: LiveProgressSpec): Promise<void> {
  if (Platform.OS === 'ios') {
    await showLiveActivity(spec);
    return;
  }
  if (Platform.OS !== 'android') return;
  await ensureChannels();
  if (Platform.OS === 'android' && isLiveProgressNativeSupported()) {
    if (showNativeLiveProgress(toNativeLiveProgressPayload(spec, liveProgressSettings.get().layout))) return;
  }
  await notifee.displayNotification(liveProgressToNotification(spec));
}

/** Cancels one live progress card across both the native renderer and Notifee fallback. */
export async function cancelLiveProgress(id: string, tag = LIVE_NOTIFICATION_TAG): Promise<void> {
  if (Platform.OS === 'ios') await endLiveActivity(id);
  if (Platform.OS === 'android' && isLiveProgressNativeSupported()) {
    cancelNativeLiveProgress(id, tag);
  }
  await cancelNotifeeSafe(id, tag);
}

/** Cancels a specific session's live progress notification cleanly. */
export async function dismissSessionLiveProgress(storageId: string, sessionId: string): Promise<void> {
  const key = `${storageId}:${sessionId}`;
  activeLiveSessions.delete(key);
  await cancelLiveProgress(liveSlotId(storageId, sessionId), LIVE_NOTIFICATION_TAG);
}

/**
 * Cancels every active native live progress card (e.g. when the user switches the feature off). Android's module keeps the cards
 * that ask: they are their question's only notification (MC-571).
 */
export function clearAllLiveProgress(): void {
  activeLiveSessions.clear();
  if (Platform.OS === 'ios') void endAllLiveActivities();
  if (Platform.OS === 'android' && isLiveProgressNativeSupported()) {
    cancelAllNativeLiveProgress();
  }
}

/** MC-569: keeps how several tasks are drawn, and draws the ones shown now that way. */
export async function chooseLiveCardLayout(layout: LiveCardLayout): Promise<void> {
  await liveProgressSettings.setLayout(layout);
  if (Platform.OS === 'android' && isLiveProgressNativeSupported()) setNativeCardLayout(layout);
  if (iosLiveActivities()) {
    await redrawLiveActivity();
    // The widget writes the boards that come while the app is closed the same way.
    await shareLiveActivityKeys(await loadedHosts()).catch(() => undefined);
  }
}

/** An iPhone draws live progress as Live Activities when it can (MC-286): iOS 16.2+, the widget built in, allowed by the user. */
function iosLiveActivities(): boolean {
  return Platform.OS === 'ios' && isLiveActivitySupported();
}

const MAX_ACTIVE_LIVE_SESSIONS = 128;
const seenPushIds = new SeenPushIds();
const activeLiveSessions = new Map<string, LiveSessionMemory>();
/** The newest live update applied per `storageId:sessionId` (its `seq`): an older one arriving late is dropped. */
const liveSeqs = new Map<string, number>();
/**
 * Cards (by id) this process last showed as completed or failed, with when: a `stopped` after it must not remove that result, and
 * the foreground live sync neither cancels it nor draws the run it settled over it. A newer run's card (a progress push, or the
 * live sync drawing a run that started later) takes the mark off.
 */
const settledLiveCards = new Map<string, number>();

/** When the card `id` was settled as a result (completed or failed) and still shows it; undefined otherwise. */
export function liveCardSettledAt(id: string): number | undefined {
  return settledLiveCards.get(id);
}

/** A newer run now owns the card `id`: a `stopped` for it may close it again. */
export function releaseSettledLiveCard(id: string): void {
  settledLiveCards.delete(id);
}
/** Pairings whose cards the foreground live sync draws from the connected host's own state; their progress pushes wait. */
let liveSyncHosts: ReadonlySet<string> = new Set();

/** The foreground live sync owns these pairings' cards (empty when the app is in the background). */
export function setLiveSyncHosts(hosts: Iterable<string>): void {
  liveSyncHosts = new Set(hosts);
}

function boundedSet<K, V>(map: Map<K, V>, key: K, value: V): void {
  map.delete(key);
  if (map.size >= MAX_ACTIVE_LIVE_SESSIONS) {
    const oldest = map.keys().next().value;
    if (oldest !== undefined) map.delete(oldest);
  }
  map.set(key, value);
}

/** Whether a live update is newer than the last one applied for its session; remembers it when it is. */
export function acceptLiveSeq(sessionKey: string, seq: number | undefined): boolean {
  if (seq === undefined) return true;
  const last = liveSeqs.get(sessionKey);
  if (last !== undefined && seq <= last) return false;
  boundedSet(liveSeqs, sessionKey, seq);
  return true;
}

function rememberLiveSession(
  key: string,
  state: LiveSessionMemory,
): void {
  if (activeLiveSessions.has(key)) {
    activeLiveSessions.delete(key);
  } else if (activeLiveSessions.size >= MAX_ACTIVE_LIVE_SESSIONS) {
    const oldest = activeLiveSessions.keys().next().value;
    if (oldest !== undefined) activeLiveSessions.delete(oldest);
  }
  activeLiveSessions.set(key, state);
}

/**
 * Requests by their notification's id: the computer's time of the push that asked, and of the one that said it no longer waits.
 * A push that comes late, or is being drawn right then, must not appear (or stay) after its answer; a request that waits again
 * (MC-571: its answer did not reach the agent) is told in a later push, which must.
 */
const requestNews = new Map<string, { asked?: number; resolved?: number }>();

const pushTime = (at: string): number => Date.parse(at) || 0;

function isResolved(id: string): boolean {
  return requestNews.get(id)?.resolved !== undefined;
}

/** Whether a request's push is news; remembers it when it is. */
function acceptRequest(id: string, at: number): boolean {
  const { asked, resolved } = requestNews.get(id) ?? {};
  // Times are whole seconds: in the answer's own second, only a request already told of can be waiting again.
  if (resolved !== undefined && (at < resolved || (at === resolved && asked === undefined))) return false;
  boundedSet(requestNews, id, { asked: at });
  return true;
}

/** MC-566: takes the notification of an answered request down, and keeps a late push from bringing it back. */
async function clearRequestNotification(id: string, at?: number): Promise<void> {
  const asked = requestNews.get(id)?.asked;
  boundedSet(requestNews, id, { asked, resolved: at ?? asked ?? 0 });
  await cancelNotifeeSafe(id);
}

/** MC-571: whether this card asks about a request (Android), so nothing but its answer or its run's later news may take it. */
export function isAskingCard(slot: string, exceptRequestId?: string): boolean {
  return nativeAskingCards().some((card) => card.id === slot && card.requestId !== exceptRequestId);
}

/** By card: the computer's time of the question it asks. */
const askedAt = new Map<string, number>();

/** MC-571: pushes may come out of order, so a card that asks ignores what its computer said before the question. */
function cameBeforeQuestion(slot: string, at: string): boolean {
  const asked = askedAt.get(slot);
  return asked !== undefined && Date.parse(at) <= asked && isAskingCard(slot);
}

/** By card: the computer's time of the last answer to a question on it. */
const answeredAt = new Map<string, number>();

/** MC-580: a `waiting` update from before the answer (the relay held it, or it came late) must not draw the wait again. */
function waitIsOver(slot: string, message: LivePushMessage): boolean {
  const answered = answeredAt.get(slot);
  return message.progress.phase === 'waiting' && answered !== undefined && Date.parse(message.at) <= answered;
}

/**
 * MC-580: the card of an answered request goes, also one this phone answered: a card that says "answered" where it asked reads as
 * a question still open. The run's next update draws the card running again. On an iPhone the task stays in the one Live
 * Activity, which says it was answered.
 */
async function settleAskingCard(storageId: string, sessionId: string, requestId: string, at?: number): Promise<void> {
  const slot = liveSlotId(storageId, sessionId);
  if (at !== undefined) boundedSet(answeredAt, slot, at);
  const note = t('phone.push.outcome.resolved');
  if (Platform.OS === 'ios') {
    await noteLiveActivityTask(slot, note, 'resolved', requestId);
  } else if (
    nativeAskingCards().some((card) => card.id === slot && card.requestId === requestId) ||
    // A card this phone answered is not listed any more; the outcome lands only on a card about this request.
    showNativeLiveOutcome(slot, LIVE_NOTIFICATION_TAG, note, false, requestId)
  ) {
    cancelNativeLiveProgress(slot, LIVE_NOTIFICATION_TAG);
  }
}

/** How long the check of one pane's requests may take, the tunnel included. */
const CHECK_TIMEOUT_MS = 10_000;

/**
 * MC-582: whether the computer's list of what waits says the question of the notification `id` (`<handle>:<push id>`), asked at `at`
 * (the computer's time too), does not wait any more. No list (an older computer), one that may have been made before the question, a
 * notification that does not say when it was asked, or one about something else: false.
 */
function isOverByList(waits: MobileState['waits'], id: string, at: unknown): boolean {
  const key = waitKeyOf(id.slice(id.indexOf(':') + 1));
  if (key === undefined || typeof at !== 'string') return false;
  if (typeof waits?.at !== 'number' || !Array.isArray(waits.keys)) return false;
  const asked = pushTime(at);
  // A push says whole seconds: one of the list's own second may be the newer of the two.
  return asked > 0 && asked + 1_000 <= waits.at && !waits.keys.includes(key);
}

/**
 * MC-566: request notifications still up for a computer this phone just heard from, whose `resolved` push never came (the phone
 * was off, iOS held it back, or the computer's app is older). Only a pane that waits for fewer answers than there are
 * notifications is asked about, and only what the computer then says is no longer waiting goes: `state` alone may be older than
 * the notification. MC-582: a bot's or loop's question is no pane's request, so the state itself lists the ones that wait; only this
 * computer's notifications are held against it.
 */
export async function clearAnsweredNotifications(
  storageId: string,
  state: Pick<MobileState, 'sessions' | 'waits'>,
): Promise<void> {
  const listed = (notifee as unknown as { getDisplayedNotifications?: typeof notifee.getDisplayedNotifications })
    .getDisplayedNotifications;
  /** By pane: what ends each one's id (`:request:<runId>:<requestId>`), and how it is taken down. */
  const shown = new Map<string, Array<{ id: string; clear: () => Promise<void> }>>();
  const add = (sessionId: string, id: string, clear: () => Promise<void>): void => {
    shown.set(sessionId, [...(shown.get(sessionId) ?? []), { id, clear }]);
  };
  for (const card of nativeAskingCards()) {
    if (card.storageId !== storageId) continue;
    add(card.sessionId, `:${REQUEST_PREFIX}${card.runId}:${card.requestId}`, () =>
      settleAskingCard(storageId, card.sessionId, card.requestId),
    );
  }
  for (const { id: displayedId, notification } of typeof listed === 'function' ? await listed.call(notifee) : []) {
    const id = notification.id ?? displayedId;
    const data = notificationData(notification.data);
    if (id === undefined || data === null || data.storageId !== storageId) continue;
    if (isOverByList(state.waits, id, notification.data?.['at'])) {
      await clearRequestNotification(id, state.waits?.at);
      continue;
    }
    if (!id.includes(`:${REQUEST_PREFIX}`)) continue;
    add(data.sessionId, id, () => clearRequestNotification(id));
  }
  for (const [sessionId, asking] of shown) {
    const session = state.sessions.find((entry) => entry.id === sessionId);
    if (session !== undefined && session.pendingPermissions + session.pendingQuestions >= asking.length) continue;
    let waiting: string[];
    try {
      waiting = await withHostClient(
        storageId,
        async (client, signal) =>
          (await client.session(sessionId, { signal })).permissions.map(
            (permission) => `:${REQUEST_PREFIX}${permission.runId}:${permission.id}`,
          ),
        CHECK_TIMEOUT_MS,
      );
    } catch (error) {
      // A pane that is gone waits for nothing; a computer that could not be asked says nothing.
      if (!(error instanceof ApiError) || error.status !== 404) continue;
      waiting = [];
    }
    for (const { id, clear } of asking) if (!waiting.some((request) => id.endsWith(request))) await clear();
  }
}

export interface ShowPushOptions {
  /** Current epoch ms; when supplied, drops pushes older than 24h or >10m in the future. */
  nowMs?: number;
}

/**
 * An FCM data message → the host's sealed message → a local notification. The pairing is the
 * one whose handle (`h`) the push came through and whose key opens it; the sealed `hostId` never
 * picks it. Duplicate `message.id`s per pairing, stale timestamps (when `options.nowMs` is set),
 * kinds switched off, or workspaces muted on this phone are dropped without a word.
 */
export async function showPush(
  remote: { data?: Record<string, unknown> },
  options?: ShowPushOptions,
): Promise<void> {
  try {
    const data = remote.data ?? {};
    const handle = data['h'];
    const payload = data['p'];
    if (data['v'] !== '1' || typeof handle !== 'string' || typeof payload !== 'string') return;
    const state = await loadedHosts();
    const storageId = await findHostByHandle(SecureStore, state.hosts.map((host) => host.id), handle);
    if (storageId === null) return;
    const token = state.tokens[storageId];
    const clientId = state.clientIds[storageId] ?? state.clientId;
    if (!token || !clientId) return;
    const opened = openPush(payload, pushKey(token, clientId), handle);
    const message = opened === null ? null : parseAnyPushMessage(opened);
    if (message === null) return;
    if (options?.nowMs !== undefined && !isFreshPushTimestamp(message.at, options.nowMs)) return;
    // MC-433: the widget follows the computer's summary even when the notification itself is muted or not shown.
    // Loaded only for a push that carries one: the widget's bridge pulls in Expo's native modules.
    if (message.widget) {
      const widget = message.widget;
      await Promise.all([import('@/lib/glance/push-widget'), import('@/lib/glance/settings')])
        .then(async ([{ followPushWidget }, { glanceSettings }]) => {
          await glanceSettings.ready;
          await followPushWidget(state.hosts, storageId, widget, Date.now(), AppState.currentState !== 'active',
            { salt: state.clientId ?? '', showNames: glanceSettings.get() });
        })
        .catch(() => undefined);
    }
    // Live updates are ordered by `seq` instead of the replay cache, so their stream never pushes alert ids out of it.
    const ordered = message.kind === PUSH_PROGRESS_KIND && message.progress.seq !== undefined;
    // A request that waits again has the id it had, and so has its answer: their time tells them from the same push twice.
    const askId = message.kind === PUSH_RESOLVED_KIND ? message.requestPushId : message.id;
    const waits = waitsForAnswer(askId);
    const request = requestOf({ id: askId });
    if (!ordered && !seenPushIds.add(`${storageId}:${message.id}${waits ? `:${message.at}` : ''}`)) return;

    // MC-566: taken down whatever is muted or switched off meanwhile.
    if (message.kind === PUSH_RESOLVED_KIND) {
      const answeredId = `${handle}:${message.requestPushId}`;
      const at = pushTime(message.at);
      if ((requestNews.get(answeredId)?.asked ?? 0) > at) return;
      await clearRequestNotification(answeredId, at);
      if (request) await settleAskingCard(storageId, message.sessionId, request.requestId, at);
      return;
    }
    const notificationId = `${handle}:${message.id}`;
    if (waits && !acceptRequest(notificationId, pushTime(message.at))) return;

    // A workspace muted on this phone drops every kind; one the phone cannot place is shown.
    if (!(await workspaceMute.shouldShow(storageId, message))) return;

    const sessionKey = `${storageId}:${message.sessionId}`;

    if (message.kind === PUSH_PROGRESS_KIND) {
      if (Platform.OS !== 'android' && !iosLiveActivities()) return;
      await liveProgressSettings.ready;
      if (!liveProgressSettings.get().enabled) return;
      if (!acceptLiveSeq(sessionKey, message.progress.seq)) return;
      // In the foreground the live sync draws this host's cards from its own state: one writer per card.
      if (liveSyncHosts.has(storageId)) return;
      const slot = liveSlotId(storageId, message.sessionId);
      if (cameBeforeQuestion(slot, message.at) || waitIsOver(slot, message)) return;
      if (message.progress.phase === 'stopped') {
        if (settledLiveCards.has(slot)) return;
        await dismissSessionLiveProgress(storageId, message.sessionId);
        return;
      }
      settledLiveCards.delete(slot);
      rememberLiveSession(sessionKey, {
        percent: message.progress.percent,
        step: message.progress.step,
        total: message.progress.total,
        startedAtMs: message.progress.startedAtMs,
        steps: message.progress.steps,
        label: message.progress.label,
        labels: message.progress.labels,
        labelsFrom: message.progress.labelsFrom,
      });
      await displayLiveProgress(buildLiveProgressSpec(message, storageId));
      return;
    }

    await pushSettings.ready;
    if (!pushSettings.get().kinds[message.kind]) return;
    await ensureChannels();

    await liveProgressSettings.ready;
    const previousLive = activeLiveSessions.get(sessionKey);
    const liveEnabled = liveProgressSettings.get().enabled;

    const slot = liveSlotId(storageId, message.sessionId);
    if ((message.kind === 'completed' || message.kind === 'failed') && !cameBeforeQuestion(slot, message.at)) {
      activeLiveSessions.delete(sessionKey);
      if (Platform.OS === 'android' && isLiveProgressNativeSupported() && liveEnabled) {
        const settled = buildSettledProgressSpec(message, storageId, previousLive);
        if (showNativeLiveProgress(toNativeLiveProgressPayload(settled, liveProgressSettings.get().layout))) {
          // The host's time of the result, as the run start the live sync compares it with is the host's too.
          const settledAt = Date.parse(message.at);
          boundedSet(settledLiveCards, liveSlotId(storageId, message.sessionId), Number.isFinite(settledAt) ? settledAt : Date.now());
          await cancelNotifeeSafe(`${handle}:${message.sessionId}:status`);
          return;
        }
      }
      // iOS: the Live Activity shows the result for a few minutes, then ends; the alert below still sounds.
      const iosSettled =
        iosLiveActivities() && liveEnabled && (await showLiveActivity(buildSettledProgressSpec(message, storageId, previousLive)));
      if (iosSettled) {
        const settledAt = Date.parse(message.at);
        boundedSet(settledLiveCards, liveSlotId(storageId, message.sessionId), Number.isFinite(settledAt) ? settledAt : Date.now());
      } else if (Platform.OS === 'android' || previousLive !== undefined) {
        await cancelLiveProgress(liveSlotId(storageId, message.sessionId), LIVE_NOTIFICATION_TAG);
      }
    } else if (request && liveEnabled && (await askOnCard(message, storageId, previousLive))) {
      // MC-569: the task's own card asks, with a sound, so there is no second notification.
      settledLiveCards.delete(liveSlotId(storageId, message.sessionId));
      // Answered while it was being drawn.
      if (isResolved(notificationId)) {
        await settleAskingCard(storageId, message.sessionId, request.requestId);
      }
      return;
    } else if (
      // Only a pane's own request: nothing would take the wait of another alert off the card (MC-580).
      request &&
      (message.kind === 'permission' || message.kind === 'question' || message.kind === 'plan') &&
      previousLive !== undefined &&
      (Platform.OS === 'android' || iosLiveActivities()) &&
      liveEnabled &&
      !isAskingCard(slot)
    ) {
      // Pause the live progress route in amber while the interactive attention alert is waiting.
      // Best-effort: a failure updating the live slot must never drop the critical attention alert.
      try {
        await displayLiveProgress(buildSettledProgressSpec(message, storageId, previousLive));
      } catch {
        // Proceed to display the interactive attention notification.
      }
    } else if (message.kind === 'signin' && (Platform.OS === 'android' || previousLive !== undefined)) {
      await dismissSessionLiveProgress(storageId, message.sessionId);
    }

    if (Platform.OS === 'ios') await ensureIosCategories().catch(() => undefined);
    if (isResolved(notificationId)) return;
    await notifee.displayNotification(toNotification(notificationFor(message, storageId, handle), message));
    // Answered while it was being drawn.
    if (isResolved(notificationId)) await cancelNotifeeSafe(notificationId);
  } catch {
    // A push that cannot be shown is dropped.
  }
}

/**
 * MC-569: Android's card of the task turns into the question. False when it cannot: no card module, a push about no pane, or a
 * card that already asks about another request of the same pane (both must stay answerable).
 */
async function askOnCard(message: PushMessage, storageId: string, previous: LiveSessionMemory | undefined): Promise<boolean> {
  if (Platform.OS !== 'android' || !isLiveProgressNativeSupported() || !isPane(message.sessionId)) return false;
  if (message.kind !== 'permission' && message.kind !== 'question' && message.kind !== 'plan') return false;
  const request = message.permission ?? message.ask ?? requestOf(message);
  if (!request) return false;
  const slot = liveSlotId(storageId, message.sessionId);
  if (isAskingCard(slot, request.requestId)) return false;
  const spec = buildSettledProgressSpec(message, storageId, previous);
  if (!showNativeLiveProgress(toNativeLiveProgressPayload(spec, liveProgressSettings.get().layout))) return false;
  const at = Date.parse(message.at);
  if (Number.isFinite(at)) boundedSet(askedAt, slot, at);
  return true;
}

let opener: ((path: string) => void) | null = null;
let pendingPath: string | null = null;
let lastOpened: { id: string; at: number } | null = null;

/** Where taps go once the app is up; a tap that came before (the app was closed) opens then. */
export function setPushOpener(open: ((path: string) => void) | null): void {
  opener = open;
  if (open === null || pendingPath === null) return;
  const path = pendingPath;
  pendingPath = null;
  open(path);
}

/** Opens the session a notification is about. */
export function openNotification(notification: Notification | undefined, open?: (path: string) => void): void {
  const rawData = notification?.data;
  const data = notificationData(rawData);
  let path: string;
  if (data !== null) {
    path = notificationPath(data);
  } else if (
    rawData &&
    rawData['kind'] === PUSH_PROGRESS_KIND &&
    typeof rawData['storageId'] === 'string' &&
    rawData['storageId'] !== ''
  ) {
    const loopId = typeof rawData['loopId'] === 'string' && rawData['loopId'] !== '' ? rawData['loopId'] : null;
    const sessionId =
      typeof rawData['sessionId'] === 'string' && rawData['sessionId'] !== '' ? rawData['sessionId'] : null;
    if (loopId !== null) {
      path = `/host/${encodeURIComponent(rawData['storageId'])}/loop/${encodeURIComponent(loopId)}`;
    } else if (sessionId !== null) {
      path = notificationPath({ storageId: rawData['storageId'], sessionId, kind: 'completed' });
    } else {
      return;
    }
  } else {
    return;
  }
  const id = notification?.id;
  if (id !== undefined) {
    const now = Date.now();
    if (lastOpened !== null && lastOpened.id === id && now - lastOpened.at < OPEN_DEDUPE_MS) return;
    lastOpened = { id, at: now };
  }
  const target = open ?? opener;
  if (target === null) pendingPath = path;
  else target(path);
}

/**
 * A tap opens the session; a button answers from the background (docs/mobile-remote.md "푸시 알림"),
 * on the pairing the notification was shown for, and the notification then says what happened.
 */
export async function handleNotificationEvent({ type, detail }: Event, open?: (path: string) => void): Promise<void> {
  const notification = detail.notification;
  const data = notificationData(notification?.data);
  if (data === null || notification === undefined) {
    if (type === EventType.PRESS && notification !== undefined) openNotification(notification, open);
    return;
  }
  if (type === EventType.PRESS) {
    openNotification(notification, open);
    return;
  }
  if (type !== EventType.ACTION_PRESS) return;
  const action = detail.pressAction?.id as PushAction;
  const outcome = isAskAction(action) ? await answerAsk(data, action, detail.input) : await answerFromNotification(
    {
      // iOS runs these buttons only once the phone is unlocked (`authenticationRequired`), and in the background, where
      // the app-state check (device-lock.ts) would always read "locked".
      isDeviceLocked: Platform.OS === 'ios' ? () => false : isDeviceLocked,
      respond: (storageId, sessionId, body) =>
        withHostClient(
          storageId,
          async (client, signal) => {
            await client.respondPermission(sessionId, body, signal);
          },
          RESPOND_TIMEOUT_MS,
        ),
      stillPending: (storageId, sessionId, requestId) =>
        withHostClient(
          storageId,
          async (client, signal) =>
            (await client.session(sessionId, { signal })).permissions.some(
              (permission) =>
                permission.id === requestId && (data.runId === undefined || permission.runId === data.runId),
            ),
          RESPOND_TIMEOUT_MS,
        ),
    },
    data,
    action,
  );
  const update = outcomeUpdate(outcome);
  // MC-285: the live card asking about the same request shows the answer too, without its buttons.
  if (outcome !== 'locked' && data.requestId !== undefined && Platform.OS === 'android') {
    showNativeLiveOutcome(liveSlotId(data.storageId, data.sessionId), LIVE_NOTIFICATION_TAG, update.body, false, data.requestId);
  }
  // MC-307: the same on the iPhone's Live Activity, whose task drops its buttons.
  if (outcome !== 'locked' && data.requestId !== undefined && Platform.OS === 'ios') {
    await noteLiveActivityTask(liveSlotId(data.storageId, data.sessionId), update.body, 'done', data.requestId);
  }
  // MC-566: the host already took this request's notification down: a note would stay up with nothing to remove it.
  if (outcome !== 'locked' && outcome !== 'failed' && notification.id !== undefined && isResolved(notification.id)) {
    await cancelNotifeeSafe(notification.id);
    return;
  }
  // iOS: the note replaces the alert quietly, and keeps the buttons only when they still work.
  const { categoryId, ...iosRest } = notification.ios ?? {};
  try {
    await notifee.displayNotification({
      ...notification,
      body: plainBody(update.body),
      ...(Platform.OS === 'ios'
        ? { ios: { ...iosRest, ...(update.keepActions && categoryId ? { categoryId } : {}), interruptionLevel: 'passive' as const } }
        : {}),
      android: {
        ...notification.android,
        channelId: notification.android?.channelId ?? CHANNEL_ATTENTION,
        visibility: VISIBILITY,
        onlyAlertOnce: true,
        actions: update.keepActions ? (notification.android?.actions ?? []) : [],
        pressAction: { id: 'default', launchActivity: 'default' },
      },
    });
  } catch {
    // The answer stands; only its note on the notification is missing.
  }
}

/** MC-569: a question's button on the notification, for a phone without the live cards. */
async function answerAsk(data: PushNotificationData, action: PushAction, input: string | undefined): Promise<PushOutcome> {
  const { storageId, sessionId, requestId, runId } = data;
  const choice = isAskAction(action) ? askChoice(action, input) : null;
  if (requestId === undefined || choice === null) return 'failed';
  if (Platform.OS !== 'ios' && isDeviceLocked()) return 'locked';
  try {
    const request = { sessionId, requestId, ...(runId !== undefined && { runId }) };
    return await withHostClient(
      storageId,
      (client, signal) => answerQuestion(client, request, choice, signal),
      RESPOND_TIMEOUT_MS,
    );
  } catch {
    return 'failed';
  }
}

async function askOnce(): Promise<void> {
  if (Platform.OS === 'ios') {
    if ((await SecureStore.getItemAsync(ASKED_KEY)) === '1') return;
    await setSecretItem(SecureStore, ASKED_KEY, '1');
    await notifee.requestPermission();
    return;
  }
  if (Platform.OS !== 'android' || Number(Platform.Version) < 33) return;
  if ((await SecureStore.getItemAsync(ASKED_KEY)) === '1') return;
  await setSecretItem(SecureStore, ASKED_KEY, '1');
  await PermissionsAndroid.request(PermissionsAndroid.PERMISSIONS.POST_NOTIFICATIONS);
}

function messagingOrNull(): ReturnType<typeof getMessaging> | null {
  try {
    return getMessaging();
  } catch {
    return null; // A build without Firebase.
  }
}

let lastToken: string | undefined;
let tokenRequest: Promise<string | null> | null = null;

/**
 * This phone's FCM token, or null in a build without Firebase. firebase.json keeps FCM's auto-init
 * off, so the phone first talks to FCM when a paired host can push; asking turns it on from then on.
 */
function currentToken(): Promise<string | null> {
  if (lastToken !== undefined) return Promise.resolve(lastToken);
  tokenRequest ??= (async () => {
    const messaging = messagingOrNull();
    if (messaging === null) return null;
    await setAutoInitEnabled(messaging, true);
    lastToken = await getToken(messaging);
    return lastToken;
  })().finally(() => {
    tokenRequest = null;
  });
  return tokenRequest;
}

/**
 * MC-287: the push token of the iPhone's Live Activity ('' while there is none). The relay keeps it with each pairing's handle, and
 * the hosts send the activity's updates through the relay, so it stays current while the app is closed.
 */
let liveActivityToken = '';

/** The current Live Activity token (the checks). */
export function currentLiveActivityToken(): string {
  return liveActivityToken;
}

function syncHost(host: { id: string; relayUrl: string }, kinds: RegisterKind[]): Promise<'registered' | 'unsupported' | 'failed'> {
  return withHostClient(
    host.id,
    async (client, signal) => {
      const info = await client.info(signal);
      if (!hasCapability(parseCapabilities(info), 'push')) return 'unsupported';
      const token = await currentToken();
      if (token === null) return 'unsupported';
      const asked: Pick<MobileClient, 'info' | 'registerPush'> = {
        info: async () => info,
        registerPush: (input) => client.registerPush(input, signal),
      };
      // An iPhone always tells the relay its activity's token ('' clears it); Android leaves it out.
      const live = Platform.OS === 'ios' ? liveActivityToken : undefined;
      return syncHostPush({ store: SecureStore, fetch: globalPushFetch, client: asked }, host, token, kinds, live);
    },
    SYNC_TIMEOUT_MS,
  );
}

/**
 * Gives every paired host that supports push this phone's current handle and kinds. False when
 * some host or its relay could not be reached.
 */
export async function syncAllHosts(fcmToken?: string): Promise<boolean> {
  if (fcmToken !== undefined) lastToken = fcmToken;
  const state = await loadedHosts();
  await pushSettings.ready;
  await liveProgressSettings.ready;
  const kinds = registerKinds();
  const results = await Promise.all(
    state.hosts
      .filter((host) => state.tokens[host.id])
      .map((host) => syncHost(host, kinds).catch(() => 'failed' as const)),
  );
  if (iosLiveActivities()) await shareLiveActivityKeys(state).catch(() => undefined);
  return !results.includes('failed');
}

/**
 * MC-287: gives the widget each pairing's push key and handle, so it can open the board a host sends through the relay, and the
 * words it writes the board with. Only pairings with a handle: a host seals for the handle it was given.
 */
export async function shareLiveActivityKeys(state: Awaited<ReturnType<typeof loadedHosts>>): Promise<boolean> {
  const keys: LiveActivityRemoteKey[] = [];
  for (const host of state.hosts) {
    const token = state.tokens[host.id];
    const clientId = state.clientIds[host.id] ?? state.clientId;
    const record = await readPushHandle(SecureStore, host.id);
    if (!token || !clientId || record === null) continue;
    keys.push({ storageId: host.id, handle: record.handle, key: toBase64(pushKey(token, clientId)) });
  }
  return setLiveActivityRemote(keys, liveActivityRemoteTexts((buttons) => actionsFor(buttons as never)), liveProgressSettings.get().layout);
}

/**
 * The kinds sent to every host: the alert switches, and `progress` while the live card is on, on Android and on an iPhone
 * that can show Live Activities (another iPhone never asks for it, so its host sends it no live updates at all).
 */
export function registerKinds(): RegisterKind[] {
  const kinds: RegisterKind[] = enabledKinds(pushSettings.get());
  // MC-566: a phone that is told of requests is told when they no longer wait.
  if (kinds.some((kind) => kind === 'permission' || kind === 'question' || kind === 'plan')) kinds.push(PUSH_RESOLVED_KIND);
  if ((Platform.OS === 'android' || iosLiveActivities()) && liveProgressSettings.get().enabled) kinds.push(PUSH_PROGRESS_KIND);
  // MC-287: an activity whose token the relay holds takes the hosts' updates while the app is closed.
  if (Platform.OS === 'ios' && kinds.includes(PUSH_PROGRESS_KIND) && liveActivityToken !== '') kinds.push(PUSH_LIVE_ACTIVITY_KIND);
  return kinds;
}

let syncTimer: ReturnType<typeof setTimeout> | undefined;
let retries = 0;

function scheduleSync(delayMs: number): void {
  if (syncTimer !== undefined) clearTimeout(syncTimer);
  syncTimer = setTimeout(() => {
    syncTimer = undefined;
    void runSync();
  }, delayMs);
}

async function runSync(): Promise<void> {
  const done = await syncAllHosts().catch(() => false);
  if (done) {
    retries = 0;
    return;
  }
  // A newer request runs anyway; past the last retry the next change or start tries again.
  if (syncTimer !== undefined || retries >= SYNC_RETRIES) return;
  scheduleSync(SYNC_RETRY_MS * 2 ** retries);
  retries += 1;
}

/** Syncs every host after `delayMs` of quiet; a later request moves it and starts the retries over. */
export function requestSync(delayMs = SYNC_DEBOUNCE_MS): void {
  retries = 0;
  scheduleSync(delayMs);
}

/** Foreground start: channels, listeners and the token, then the one-time Android 13 prompt. Returns a cleanup. */
export async function startPush(): Promise<() => void> {
  await ensureChannels().catch(() => undefined);
  if (Platform.OS === 'ios') await ensureIosCategories().catch(() => undefined);
  const messaging = messagingOrNull();
  if (messaging === null) {
    await askOnce().catch(() => undefined);
    return () => undefined;
  }
  // Listening starts before the permission prompt, so a push arriving while it is up is not lost.
  const stopToken = onTokenRefresh(messaging, (token) => {
    lastToken = token;
    requestSync();
  });
  const stopMessages = onMessage(messaging, (remote) =>
    showPush(remote as { data?: Record<string, unknown> }, { nowMs: Date.now() }),
  );
  // MC-287: a new activity (or one that ended) changes what the relay and the hosts are told.
  const stopLiveToken =
    Platform.OS === 'ios'
      ? listenForLiveActivityToken((token) => {
          if (token === liveActivityToken) return;
          liveActivityToken = token;
          requestSync();
        })
      : () => undefined;
  requestSync();
  await askOnce().catch(() => undefined);
  return () => {
    stopToken();
    stopMessages();
    stopLiveToken();
    if (syncTimer !== undefined) clearTimeout(syncTimer);
    syncTimer = undefined;
  };
}

let currentViewedSession: { storageId: string; sessionId: string } | null = null;
const viewingListeners = new Set<() => void>();

export function currentViewingSession(): { storageId: string; sessionId: string } | null {
  return currentViewedSession;
}

export function subscribeViewingSession(listener: () => void): () => void {
  viewingListeners.add(listener);
  return () => {
    viewingListeners.delete(listener);
  };
}

function updateViewedSession(storageId: string, sessionId: string | null): void {
  const next = sessionId === null ? null : { storageId, sessionId };
  if (
    currentViewedSession?.storageId === next?.storageId &&
    currentViewedSession?.sessionId === next?.sessionId
  ) {
    return;
  }
  currentViewedSession = next;
  if (next !== null) {
    void dismissSessionLiveProgress(next.storageId, next.sessionId);
  }
  for (const listener of viewingListeners) {
    try {
      listener();
    } catch {
      // One broken listener must not keep others from hearing.
    }
  }
}

/** The one viewing reporter: the session screen enters and leaves; app state pauses it. */
export const pushViewing = createViewingReporter({
  send: (storageId, sessionId) => {
    updateViewedSession(storageId, sessionId);
    return withHostClient(
      storageId,
      async (client, signal) => {
        await client.reportViewing(sessionId, signal);
      },
      10_000,
    );
  },
  setInterval: (run, ms) => setInterval(run, ms),
  clearInterval: (handle) => clearInterval(handle as ReturnType<typeof setInterval>),
});
