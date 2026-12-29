import { Platform, TurboModuleRegistry } from 'react-native';

export interface NativeLiveProgressPayload {
  /** MC-569: a card for each task, or one board that lists them all. */
  layout: 'cards' | 'board';
  id: string;
  tag: string;
  channelId: string;
  title: string;
  statusLine: string;
  badgeLabel: string;
  progressText: string;
  contentLine: string;
  subText: string;
  shortCriticalText: string;
  stageStart: string;
  stageCaption: string;
  stageEnd: string;
  percent: number;
  phase: string;
  accentColor: string;
  trackColor: string;
  segments: Array<{ weight: number; color: string }>;
  milestones: Array<{ position: number; reached: boolean; current: boolean }>;
  /** The shown plan steps (at most 5), drawn as nodes with a kind glyph; empty for one plain bar. Older modules ignore it. */
  steps: Array<{ kind: 'analyze' | 'work' | 'verify' | 'finish'; state: 'done' | 'current' | 'pending' | 'failed' }>;
  /** Plan steps left out before and after `steps`: the track shows it goes on ("‹ +N", "+N ›"). */
  hiddenBefore: number;
  hiddenAfter: number;
  /** The marker's place on the drawn track (relative to the shown steps); `percent` is the whole run's. */
  trackPercent: number;
  startedAtMs: number;
  ongoing: boolean;
  /** `Notification.Builder.setTimeoutAfter`; 0 keeps the card until it is replaced or cancelled. */
  timeoutAfterMs: number;
  onlyAlertOnce: boolean;
  autoCancel: boolean;
  requestPromotedOngoing: boolean;
  groupId: string;
  sortKey: string;
  deepLink: string;
  /** MC-285 (an older module ignores these and draws the MC-275 card): see `LiveProgressSpec`. */
  stepTitle: string;
  stepRows: Array<{ label: string; state: 'done' | 'current' | 'pending' | 'failed' }>;
  stepRowsMore: number;
  /** "+2단계 더", or "" when nothing is left out. */
  moreText: string;
  actions: Array<{ id: string; title: string }>;
  resultLine: string;
  changedFiles: string[];
  changedMore: number;
  question: string;
  ringText: string;
  ringPercent: number;
  bar: string;
  /** Passed to the button's headless task; ids only, never a secret. "" when absent. */
  target: { storageId: string; sessionId: string; requestId: string; runId: string; buttons: string };
  /** The words the module shows by itself: the 멈출까요? card, and while a button's answer is on its way. */
  texts: {
    stopPrompt: string;
    stopConfirm: string;
    stopCancel: string;
    sending: string;
    failed: string;
    /** A group summary's title (MC-306), with `{count}` left for the module to fill: "작업 {count}개", "확인 필요 {count}". */
    groupTasks: string;
    groupAttention: string;
    /** The digest Live Update while two tasks or more run (MC-312). */
    digestTitle: string;
    digestChip: string;
    digestChipAttention: string;
    /** The board's header and its last line (MC-569): "답 필요 {count}", "외 {count}개". */
    boardWaiting: string;
    boardRunning: string;
    boardDone: string;
    boardFailed: string;
    boardMore: string;
  };
}

/** A shown card that asks about a request (MC-569). */
export interface NativeAskingCard {
  id: string;
  tag: string;
  storageId: string;
  sessionId: string;
  requestId: string;
  runId: string;
}

export interface MightyLiveProgressNativeModule {
  isSupported(): boolean;
  supportsPromotedLiveUpdates(): boolean;
  ensureChannel(channelId: string, name: string, description: string, importance: number): boolean;
  showProgress(payload: NativeLiveProgressPayload): boolean;
  /**
   * Redraws a shown card with `text` as what happened; its buttons stay only with `keepActions`. With `requestId`, only a card
   * still asking about that request changes. False when no such card is shown.
   */
  showOutcome?(id: string, tag: string, text: string, keepActions: boolean, requestId: string | null): boolean;
  /** MC-569: the shown cards whose request is not known to be answered. */
  askingCards?(): NativeAskingCard[];
  /** MC-569: draws the shown cards again, quietly, one each or as one board. */
  setCardLayout?(layout: string): boolean;
  cancel(id: string, tag?: string | null): boolean;
  cancelAll(): boolean;
}

const MODULE_NAME = 'MightyLiveProgress';

function expoGlobalModule(): MightyLiveProgressNativeModule | null {
  const g = globalThis as { expo?: { modules?: Record<string, unknown> } };
  const found = g.expo?.modules?.[MODULE_NAME];
  return typeof found === 'object' && found !== null ? (found as MightyLiveProgressNativeModule) : null;
}

function nativeModule(): MightyLiveProgressNativeModule | null {
  if (Platform.OS !== 'android') return null;
  const direct = expoGlobalModule();
  if (direct !== null) return direct;
  // Only load `expo` when the React Native TurboModuleRegistry is actually present (avoids
  // pulling in expo-asset/expo-constants under minimal react-native mocks in unit tests).
  if (typeof TurboModuleRegistry?.get !== 'function') return null;
  try {
    const expo = require('expo') as {
      requireOptionalNativeModule?: <T>(name: string) => T | null;
    };
    return expo.requireOptionalNativeModule?.<MightyLiveProgressNativeModule>(MODULE_NAME) ?? null;
  } catch {
    return null;
  }
}

export function isLiveProgressNativeSupported(): boolean {
  const mod = nativeModule();
  if (!mod) return false;
  try {
    return mod.isSupported() === true;
  } catch {
    return false;
  }
}

export function supportsPromotedLiveUpdates(): boolean {
  const mod = nativeModule();
  if (!mod) return false;
  try {
    return mod.supportsPromotedLiveUpdates() === true;
  } catch {
    return false;
  }
}

export function ensureLiveProgressChannel(
  channelId: string,
  name: string,
  description: string,
  importance: number,
): boolean {
  const mod = nativeModule();
  if (!mod) return false;
  try {
    return mod.ensureChannel(channelId, name, description, importance) === true;
  } catch {
    return false;
  }
}

export function showNativeLiveProgress(payload: NativeLiveProgressPayload): boolean {
  const mod = nativeModule();
  if (!mod) return false;
  try {
    return mod.showProgress(payload) === true;
  } catch {
    return false;
  }
}

export function showNativeLiveOutcome(
  id: string,
  tag: string,
  text: string,
  keepActions: boolean,
  requestId?: string,
): boolean {
  const mod = nativeModule();
  if (!mod || typeof mod.showOutcome !== 'function') return false;
  try {
    return mod.showOutcome(id, tag, text, keepActions, requestId ?? null) === true;
  } catch {
    return false;
  }
}

export function nativeAskingCards(): NativeAskingCard[] {
  const mod = nativeModule();
  if (!mod || typeof mod.askingCards !== 'function') return [];
  try {
    const cards = mod.askingCards();
    return Array.isArray(cards) ? cards : [];
  } catch {
    return [];
  }
}

export function setNativeCardLayout(layout: 'cards' | 'board'): boolean {
  const mod = nativeModule();
  if (!mod || typeof mod.setCardLayout !== 'function') return false;
  try {
    return mod.setCardLayout(layout) === true;
  } catch {
    return false;
  }
}

export function cancelNativeLiveProgress(id: string, tag?: string): boolean {
  const mod = nativeModule();
  if (!mod) return false;
  try {
    return mod.cancel(id, tag ?? null) === true;
  } catch {
    return false;
  }
}

export function cancelAllNativeLiveProgress(): boolean {
  const mod = nativeModule();
  if (!mod) return false;
  try {
    return mod.cancelAll() === true;
  } catch {
    return false;
  }
}
