import { Platform, TurboModuleRegistry } from 'react-native';

import type { LiveProgressSpec } from '@/lib/push/live-progress';

/**
 * The iPhone's live progress card (MC-286): a Live Activity on the lock screen and in the Dynamic Island, drawn by the
 * MightyLiveActivity widget extension (modules/live-progress/widget) from the state below. The app starts, updates and
 * ends it itself while it runs (in front, or woken by a silent push); iOS starts one only while the app is in front.
 */

/** `MightyLiveActivityAttributes.ContentState` in modules/live-progress/ios, as the module takes it. */
export interface LiveActivityState {
  title: string;
  /** The computer and workspace. */
  hostName: string;
  /** The current step's name, else what the run is doing. */
  stepTitle: string;
  nextTitle?: string;
  /** 1-based; 0 with `stepTotal` 0 when the run has no plan. */
  stepIndex: number;
  stepTotal: number;
  percent: number;
  phase: string;
  /** One character per plan step (d done, c current, p pending, f failed); empty for a plain bar. */
  segments: string;
  contentLine: string;
  /** Epoch ms of the run's start (the elapsed timer); 0 when unknown. */
  startedAtMs: number;
  resultLine?: string;
  waiting: boolean;
  deepLink: string;
}

/** The longest plan drawn as one cell per step; a longer one is a plain bar. */
export const MAX_ACTIVITY_SEGMENTS = 40;
/** How long a completed or failed run's result stays on the lock screen. */
export const LIVE_ACTIVITY_RESULT_DISMISS_SEC = 5 * 60;

type StepRowState = 'done' | 'current' | 'pending' | 'failed';

/**
 * Fields MC-285 adds to `LiveProgressSpec` (the current step's name, the plan's rows, the result); read as optional until
 * that lands, with the older fields as the fallback.
 */
type RichSpec = LiveProgressSpec &
  Partial<{
    stepTitle: string;
    stepRows: Array<{ label: string; state: StepRowState }>;
    stepRowsMore: number;
    resultLine: string;
    changedFiles: string[];
    changedMore: number;
    question: string;
  }>;

const SEGMENT: Record<StepRowState, string> = { done: 'd', current: 'c', pending: 'p', failed: 'f' };

/** One character per plan step: the shown window of steps with the steps before it done and after it pending. */
function segmentsFor(spec: LiveProgressSpec): string {
  const shown = spec.steps ?? [];
  if (shown.length === 0) return '';
  const count = spec.hiddenBefore + shown.length + spec.hiddenAfter;
  if (count > MAX_ACTIVITY_SEGMENTS) return '';
  if (spec.phase === 'completed') return 'd'.repeat(count);
  const failed = spec.phase === 'failed';
  const window = shown
    .map((step) => {
      const state = step.state as StepRowState;
      return state === 'current' && failed ? 'f' : (SEGMENT[state] ?? 'p');
    })
    .join('');
  return 'd'.repeat(spec.hiddenBefore) + window + 'p'.repeat(spec.hiddenAfter);
}

function stepCount(spec: LiveProgressSpec): { index: number; total: number } {
  const total = spec.total !== undefined && Number.isFinite(spec.total) ? Math.floor(spec.total) : 0;
  const step = spec.step !== undefined && Number.isFinite(spec.step) ? Math.floor(spec.step) : 0;
  if (total <= 0 || step <= 0) return { index: 0, total: 0 };
  return { index: Math.min(step, total), total };
}

/** The Live Activity's state for a card the app built (from a push or from the connected host's own state). */
export function liveActivityStateFor(spec: LiveProgressSpec): LiveActivityState {
  const rich = spec as RichSpec;
  const rows = rich.stepRows ?? [];
  const currentAt = rows.findIndex((row) => row.state === 'current' || row.state === 'failed');
  const currentRow = currentAt >= 0 ? rows[currentAt] : undefined;
  const nextRow = rows.slice(currentAt + 1).find((row) => row.state === 'pending');
  const settled = spec.phase === 'completed' || spec.phase === 'failed';
  const waiting = spec.phase === 'waiting';
  const { index, total } = stepCount(spec);
  const state: LiveActivityState = {
    title: spec.title,
    hostName: spec.subText,
    stepTitle: rich.stepTitle || currentRow?.label || spec.contentLine,
    stepIndex: index,
    stepTotal: total,
    percent: spec.percent,
    phase: spec.phase,
    segments: segmentsFor(spec),
    contentLine: (waiting && rich.question) || spec.contentLine,
    startedAtMs: spec.startedAtMs ?? 0,
    waiting,
    deepLink: spec.deepLink,
  };
  if (currentAt >= 0 && nextRow && !settled) state.nextTitle = nextRow.label;
  if (settled) state.resultLine = rich.resultLine || spec.contentLine;
  return state;
}

interface MightyLiveActivityNativeModule {
  isLiveActivitySupported(): boolean;
  startOrUpdateActivity(id: string, state: LiveActivityState, staleAfterSec: number): Promise<boolean>;
  endActivity(id: string, finalState: LiveActivityState | null, dismissAfterSec: number): Promise<boolean>;
  endAll(): Promise<boolean>;
}

const MODULE_NAME = 'MightyLiveProgress';

function nativeModule(): MightyLiveActivityNativeModule | null {
  if (Platform.OS !== 'ios') return null;
  const g = globalThis as { expo?: { modules?: Record<string, unknown> } };
  const direct = g.expo?.modules?.[MODULE_NAME];
  if (typeof direct === 'object' && direct !== null) return direct as MightyLiveActivityNativeModule;
  // Only load `expo` where React Native's registry is there (not under the unit tests' minimal mocks).
  if (typeof TurboModuleRegistry?.get !== 'function') return null;
  try {
    const expo = require('expo') as { requireOptionalNativeModule?: <T>(name: string) => T | null };
    return expo.requireOptionalNativeModule?.<MightyLiveActivityNativeModule>(MODULE_NAME) ?? null;
  } catch {
    return null;
  }
}

/** Whether this iPhone can show Live Activities now (iOS 16.2+, a build with the widget, and the user allows them). */
export function isLiveActivitySupported(): boolean {
  const mod = nativeModule();
  if (!mod || typeof mod.isLiveActivitySupported !== 'function') return false;
  try {
    return mod.isLiveActivitySupported() === true;
  } catch {
    return false;
  }
}

/**
 * Shows a card as the slot's Live Activity: a running or waiting run starts or updates it (stale after the card's
 * timeout), a completed or failed one shows its result for a few minutes and ends, a stopped one ends at once.
 * True when an activity was shown or ended with the result.
 */
export async function showLiveActivity(spec: LiveProgressSpec): Promise<boolean> {
  const mod = nativeModule();
  if (!mod) return false;
  try {
    if (spec.phase === 'stopped') return (await mod.endActivity(spec.id, null, 0)) === true;
    const state = liveActivityStateFor(spec);
    if (spec.phase === 'completed' || spec.phase === 'failed') {
      return (await mod.endActivity(spec.id, state, LIVE_ACTIVITY_RESULT_DISMISS_SEC)) === true;
    }
    const staleAfterSec = spec.timeoutAfterMs > 0 ? Math.round(spec.timeoutAfterMs / 1000) : 0;
    return (await mod.startOrUpdateActivity(spec.id, state, staleAfterSec)) === true;
  } catch {
    return false;
  }
}

/** Ends the slot's Live Activity at once. */
export async function endLiveActivity(id: string): Promise<void> {
  const mod = nativeModule();
  if (!mod) return;
  try {
    await mod.endActivity(id, null, 0);
  } catch {
    // Best-effort: iOS ends a forgotten activity itself after eight hours.
  }
}

/** Ends every Live Activity (the switch went off). */
export async function endAllLiveActivities(): Promise<void> {
  const mod = nativeModule();
  if (!mod) return;
  try {
    await mod.endAll();
  } catch {
    // Best-effort, as above.
  }
}
