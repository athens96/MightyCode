import { Platform, TurboModuleRegistry } from 'react-native';

export interface NativeLiveProgressPayload {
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
  steps: Array<{ kind: 'analyze' | 'work' | 'verify' | 'finish'; state: 'done' | 'current' | 'pending' }>;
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
}

export interface MightyLiveProgressNativeModule {
  isSupported(): boolean;
  supportsPromotedLiveUpdates(): boolean;
  ensureChannel(channelId: string, name: string, description: string, importance: number): boolean;
  showProgress(payload: NativeLiveProgressPayload): boolean;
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
