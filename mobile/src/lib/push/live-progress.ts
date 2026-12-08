import { redactNotificationText } from '@/lib/push/redact';
import type {
  MobileLoop,
  MobileProgressRow,
  MobileSessionDetail,
  MobileSessionSummary,
  MobileState,
} from '@/api/types';
import { t } from '@/lib/i18n';
import type { NativeLiveProgressPayload } from '@/lib/push/live-progress-native';
import {
  LIVE_TIMEOUT_DEFAULT_MS,
  type LivePushMessage,
  type PushMessage,
  type PushProgress,
  type PushProgressPhase,
} from '@/lib/push/message';
import { CHANNEL_LIVE, CHANNEL_WORK, notificationPath } from '@/lib/push/notification';
import {
  stepKindFromPhase,
  stepKindFromText,
  stepsCode,
  windowSteps,
  type ProgressStep,
  type StepKind,
} from '@/lib/push/steps';

export { CHANNEL_LIVE };
export const LIVE_NOTIFICATION_TAG = 'mighty-live';
/** Maximum simultaneous live progress cards in the Android shade so multi-agent runs stay tidy. */
export const MAX_LIVE_NOTIFICATIONS = 3;

const COLOR_RUN = '#2A5FEE';
const COLOR_WAIT = '#FFA81F';
const COLOR_DONE = '#08804A';
const COLOR_ERR = '#D42F22';
const COLOR_STOP = '#667085';
const COLOR_TRACK = '#DDE1E9';
const COLOR_ANALYZE = '#4B7BF5';
const COLOR_VERIFY = '#0A7480';
/** A done step's tint by kind: the glyph says the kind, the tint only hints it. */
const KIND_COLOR: Record<StepKind, string> = {
  analyze: COLOR_ANALYZE,
  work: COLOR_RUN,
  verify: COLOR_VERIFY,
  finish: COLOR_DONE,
};
/** The most plan steps the phone lays out from a bare step count. */
const MAX_COUNTED_STEPS = 1_000;

/** Literal locale keys so `scripts/check-locales.js` tracks every usage statically. */
const PHASE_KEY: Record<PushProgressPhase, string> = {
  starting: 'phone.push.phase.starting',
  analyzing: 'phone.push.phase.analyzing',
  working: 'phone.push.phase.working',
  verifying: 'phone.push.phase.verifying',
  waiting: 'phone.push.phase.waiting',
  finishing: 'phone.push.phase.finishing',
  completed: 'phone.push.phase.completed',
  failed: 'phone.push.phase.failed',
  stopped: 'phone.push.phase.stopped',
};

export interface LiveProgressSegment {
  /** Relative positive weight along the route line (typically summing to 100). */
  weight: number;
  /** Hex `#RRGGBB` segment tint. */
  color: string;
}

export interface LiveProgressMilestone {
  /** Position along the route line (0..100). */
  position: number;
  /** True when the current progress has reached or passed this waypoint. */
  reached: boolean;
  /** True when this waypoint is the active focus stop. */
  current: boolean;
}

/** One plan step the card draws as a node with a glyph for its kind. */
export type LiveProgressStep = ProgressStep;

/** What the card's track draws: the shown steps (or none: one plain bar), and where the marker sits on it. */
export interface LiveProgressTrack {
  segments: LiveProgressSegment[];
  milestones: LiveProgressMilestone[];
  /** The shown steps, at most `MAX_VISIBLE_STEPS`; empty when the run has no steps (one bar with the phase marker). */
  steps: LiveProgressStep[];
  /** Plan steps left out before and after `steps` (the card marks that the track goes on). */
  hiddenBefore: number;
  hiddenAfter: number;
  /** The marker's place on the drawn track (0..100): relative to the shown steps, not the whole plan. */
  trackPercent: number;
}

export interface LiveProgressSpec {
  id: string;
  tag: string;
  groupId: string;
  sortKey: string;
  channelId: string;
  /** Compact status-bar pill text (Android 16 Live Updates `shortCriticalText`, <= 7 scalars). */
  shortCriticalText: string;
  /** Bold single-line task title for the custom RemoteViews header. */
  title: string;
  /** Single-line combined status header (used by Android 16 ProgressStyle & Notifee fallback). */
  statusLine: string;
  /** Colored status pill text (e.g. "작업 중", "검증 중", "확인 대기", "완료"). */
  badgeLabel: string;
  /** Right-aligned tabular progress readout (e.g. "3/5" or "62%" or "100%"). */
  progressText: string;
  /** Crisp one-line description of what is actively happening right now. */
  contentLine: string;
  /** Host & workspace sub-text next to the app name ("Mac Studio · demo"). */
  subText: string;
  /** Expanded-view start caption ("시작" / "Start"). */
  stageStart: string;
  /** Expanded-view current stage caption ("3/5단계 · 검증 중" or "작업 중 · 62%"). */
  stageCaption: string;
  /** Expanded-view destination caption ("완료" / "Done"). */
  stageEnd: string;
  /** Clamped integer 0..100. */
  percent: number;
  phase: PushProgressPhase;
  accentColor: string;
  trackColor: string;
  segments: LiveProgressSegment[];
  milestones: LiveProgressMilestone[];
  /** The shown plan steps (see `LiveProgressTrack`). */
  steps: LiveProgressStep[];
  hiddenBefore: number;
  hiddenAfter: number;
  /** The marker's place on the drawn track; `percent` stays the whole run's progress. */
  trackPercent: number;
  step?: number;
  total?: number;
  startedAtMs?: number;
  indeterminate: boolean;
  ongoing: boolean;
  /** An ongoing card goes away on its own after this long without a newer update (0: never, for settled cards). */
  timeoutAfterMs: number;
  onlyAlertOnce: boolean;
  autoCancel: boolean;
  requestPromotedOngoing: boolean;
  deepLink: string;
  data: Record<string, string>;
}

/** Deterministic per-session live notification slot so FCM pushes & live polls morph the same card. */
export function liveSlotId(storageId: string, sessionId: string): string {
  return `live:${storageId}:${sessionId}`;
}

/** Per-host Android notification group key so notifications cluster cleanly by computer. */
export function hostGroupId(storageId: string): string {
  return `mightycode:host:${storageId}`;
}

/** Lexicographic Android sort key: 0=needs attention, 1=active live progress, 2=settled work. */
export function sortKeyFor(tier: 'attention' | 'live' | 'work', key: string): string {
  const prefix = tier === 'attention' ? '0' : tier === 'live' ? '1' : '2';
  return `${prefix}-${key}`;
}

export function clampPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(100, Math.round(value)));
}

export function compactOneLine(raw: string, maxChars = 140): string {
  const collapsed = raw.replace(/[\r\n\t]+/g, ' ').replace(/\s{2,}/g, ' ').trim();
  const scalars = [...collapsed];
  if (scalars.length <= maxChars) return collapsed;
  return `${scalars.slice(0, Math.max(1, maxChars - 1)).join('')}…`;
}

/** Strips raw Markdown syntax from agent previews so one-line Android notifications read cleanly. */
function cleanNotificationPreview(raw: string, maxChars = 120): string {
  const stripped = raw
    // Remove fenced code block markers (` ```lang ` or ` ``` `) while keeping inner code text.
    .replace(/```[A-Za-z0-9_-]*\s*/g, ' ')
    // Unwrap Markdown images and links: `![alt](url)` -> `alt`, `[label](url)` -> `label`.
    .replace(/!?\[([^\]]+)\]\([^)]*\)/g, '$1')
    // Strip leading heading hashes, blockquote carets, and list bullets at line starts only (preserves CLI flags like `-p`).
    .replace(/(^|\r?\n)[ \t]*(?:#{1,6}[ \t]+|>[ \t]*|[-*•][ \t]+)/g, '$1')
    // Strip bold/strikethrough/inline-code markers while preserving snake_case identifiers.
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/__([^_]+)__/g, '$1')
    .replace(/~~([^~]+)~~/g, '$1')
    .replace(/`([^`]+)`/g, '$1');
  return compactOneLine(stripped, maxChars);
}

export function phaseLabel(phase: PushProgressPhase): string {
  return t(PHASE_KEY[phase]);
}

export function phaseAccentColor(phase: PushProgressPhase): string {
  switch (phase) {
    case 'waiting':
      return COLOR_WAIT;
    case 'completed':
      return COLOR_DONE;
    case 'failed':
      return COLOR_ERR;
    case 'stopped':
      return COLOR_STOP;
    case 'verifying':
      return COLOR_VERIFY;
    default:
      return COLOR_RUN;
  }
}

export function isActivePhase(phase: PushProgressPhase): boolean {
  return phase !== 'completed' && phase !== 'failed' && phase !== 'stopped';
}

function normalizeStepTotal(step?: number, total?: number): { step: number; total: number } | null {
  if (step === undefined || total === undefined) return null;
  if (!Number.isFinite(step) || !Number.isFinite(total)) return null;
  const cleanTotal = Math.floor(total);
  if (cleanTotal <= 0) return null;
  return { step: Math.max(1, Math.min(Math.floor(step), cleanTotal)), total: cleanTotal };
}

/**
 * Android 16 Live Update status-bar chip text (`shortCriticalText`), strictly capped at 7
 * Unicode scalars so it never truncates awkwardly in the status bar pill.
 */
export function shortCriticalTextFor(
  phase: PushProgressPhase,
  percent: number,
  step?: number,
  total?: number,
): string {
  const clip = (value: string): string => [...value].slice(0, 7).join('');
  if (phase === 'waiting') return clip(t('phone.push.chip.waiting'));
  if (phase === 'completed') return clip(t('phone.push.chip.done'));
  if (phase === 'failed') return clip(t('phone.push.chip.failed'));
  if (phase === 'stopped') return clip(t('phone.push.chip.stopped'));
  const normalized = normalizeStepTotal(step, total);
  if (normalized !== null) {
    const ratio = `${normalized.step}/${normalized.total}`;
    if ([...ratio].length <= 7) return ratio;
  }
  return `${clampPercent(percent)}%`;
}

export function progressReadoutFor(
  phase: PushProgressPhase,
  percent: number,
  step?: number,
  total?: number,
): string {
  if (phase === 'completed') return '100%';
  const normalized = normalizeStepTotal(step, total);
  if (normalized !== null) {
    return `${normalized.step}/${normalized.total}`;
  }
  return `${clampPercent(percent)}%`;
}

export function stageCaptionFor(
  phase: PushProgressPhase,
  percent: number,
  step?: number,
  total?: number,
  label?: string,
): string {
  const normalized = normalizeStepTotal(step, total);
  if (label && label.trim() !== '') {
    const clean = compactOneLine(label, 48);
    if (normalized !== null) {
      return `${normalized.step}/${normalized.total} · ${clean}`;
    }
    return clean;
  }
  const phaseText = phaseLabel(phase);
  if (normalized !== null) {
    return t('phone.push.progress.stepSummary', {
      step: String(normalized.step),
      total: String(normalized.total),
      phase: phaseText,
    });
  }
  return t('phone.push.progress.percentSummary', {
    phase: phaseText,
    percent: String(clampPercent(percent)),
  });
}

/**
 * Every plan step of the run: the host's steps when they match the count, else `total` steps of unknown kind (`work`) with
 * the one in progress taking the phase's kind, else none. A run that completed has every step done; a running one with no
 * step in progress works on its first pending step.
 */
export function resolveSteps(
  phase: PushProgressPhase,
  step?: number,
  total?: number,
  steps?: readonly ProgressStep[],
): ProgressStep[] {
  const normalized = normalizeStepTotal(step, total);
  let list: ProgressStep[];
  if (steps && steps.length > 0 && (normalized === null || steps.length === normalized.total)) {
    list = steps.map((s) => ({ kind: s.kind, state: s.state }));
  } else if (normalized !== null) {
    const count = Math.min(normalized.total, MAX_COUNTED_STEPS);
    const current = Math.min(normalized.step, count) - 1;
    const currentKind = stepKindFromPhase(phase);
    list = Array.from({ length: count }, (_, i): ProgressStep => ({
      kind: i === current ? currentKind : 'work',
      state: i < current ? 'done' : i === current ? 'current' : 'pending',
    }));
  } else {
    return [];
  }
  if (phase === 'completed') return list.map((s) => ({ kind: s.kind, state: 'done' }));
  if (!list.some((s) => s.state === 'current')) {
    const next = list.findIndex((s) => s.state === 'pending');
    if (next >= 0) list[next] = { kind: list[next]!.kind, state: 'current' };
  }
  return list;
}

function equalWeights(count: number): number[] {
  const base = Math.floor(100 / count);
  let remainder = 100 - base * count;
  return Array.from({ length: count }, () => {
    const extra = remainder > 0 ? 1 : 0;
    remainder -= extra;
    return base + extra;
  });
}

/**
 * The track of a card. With steps, one equal segment per shown step (done: its kind's tint, current: the phase colour,
 * pending: the track grey), milestones at the step boundaries, and the marker in the middle of the focus step. Without
 * steps, one plain bar in the phase colour up to `percent`: no made-up stage divisions.
 */
export function buildTrack(
  phase: PushProgressPhase,
  percent: number,
  step?: number,
  total?: number,
  steps?: readonly ProgressStep[],
): LiveProgressTrack {
  const accent = phaseAccentColor(phase);
  const completed = phase === 'completed';
  const window = windowSteps(resolveSteps(phase, step, total, steps));
  const shown = window.steps;
  if (shown.length === 0) {
    const clamped = completed ? 100 : clampPercent(percent);
    return {
      segments: [{ weight: 100, color: accent }],
      milestones: [
        { position: 0, reached: true, current: false },
        { position: 100, reached: completed, current: false },
      ],
      steps: [],
      hiddenBefore: 0,
      hiddenAfter: 0,
      trackPercent: clamped,
    };
  }
  const count = shown.length;
  const weights = equalWeights(count);
  const segments = shown.map((s, i) => ({
    weight: weights[i]!,
    color: completed ? COLOR_DONE : s.state === 'done' ? KIND_COLOR[s.kind] : s.state === 'current' ? accent : COLOR_TRACK,
  }));
  const focus = shown[window.focus];
  const focusPlace = focus === undefined ? 0 : focus.state === 'done' ? window.focus + 1 : focus.state === 'current' ? window.focus + 0.5 : window.focus;
  const trackPercent = completed ? 100 : clampPercent((focusPlace / count) * 100);
  const active = isActivePhase(phase);
  const milestones = Array.from({ length: count + 1 }, (_, i): LiveProgressMilestone => ({
    position: Math.round((i * 100) / count),
    reached: completed || i === 0 || shown[i - 1]!.state === 'done',
    current: active && i === window.focus,
  }));
  return { segments, milestones, steps: shown, hiddenBefore: window.hiddenBefore, hiddenAfter: window.hiddenAfter, trackPercent };
}

/** The track's segments (see `buildTrack`). */
export function buildSegments(
  phase: PushProgressPhase,
  percent: number,
  step?: number,
  total?: number,
  steps?: readonly ProgressStep[],
): LiveProgressSegment[] {
  return buildTrack(phase, percent, step, total, steps).segments;
}

/** The track's waypoints (0..100) at the shown step boundaries, or the two ends of a plain bar (see `buildTrack`). */
export function buildMilestones(
  phase: PushProgressPhase,
  percent: number,
  step?: number,
  total?: number,
  steps?: readonly ProgressStep[],
): LiveProgressMilestone[] {
  return buildTrack(phase, percent, step, total, steps).milestones;
}

function buildDeepLink(path: string): string {
  const clean = path.startsWith('/') ? path.slice(1) : path;
  return `mightycode://${clean}`;
}

function subTextFor(hostName: string, workspace: string): string {
  const cleanHost = compactOneLine(hostName, 40);
  const cleanWs = compactOneLine(workspace, 40);
  if (cleanHost && cleanWs) return `${cleanHost} · ${cleanWs}`;
  return cleanHost || cleanWs;
}

function defaultPercentForPhase(phase: PushProgressPhase): number {
  switch (phase) {
    case 'starting':
      return 12;
    case 'analyzing':
      return 30;
    case 'working':
      return 58;
    case 'verifying':
      return 82;
    case 'waiting':
      return 55;
    case 'finishing':
      return 92;
    case 'completed':
      return 100;
    case 'failed':
      return 70;
    case 'stopped':
      return 50;
  }
}

export function inferPhaseFromText(text: string): PushProgressPhase {
  const lower = text.toLowerCase();
  if (/(test|spec|jest|vitest|pytest|cargo\s+test|build|lint|typecheck|tsc|verify|check)/.test(lower)) {
    return 'verifying';
  }
  if (/(read|grep|glob|search|find|explore|inspect|analy|plan)/.test(lower)) {
    return 'analyzing';
  }
  if (/(commit|merge|finish|cleanup|summary)/.test(lower)) {
    return 'finishing';
  }
  return 'working';
}

/** The phase a plan step's kind suggests. */
function phaseOfKind(kind: StepKind): PushProgressPhase {
  switch (kind) {
    case 'analyze':
      return 'analyzing';
    case 'verify':
      return 'verifying';
    case 'finish':
      return 'finishing';
    default:
      return 'working';
  }
}

interface BuildCoreInput {
  id: string;
  storageId: string;
  sessionId: string;
  channelId: string;
  title: string;
  contentLine: string;
  subText: string;
  phase: PushProgressPhase;
  percent: number;
  step?: number;
  total?: number;
  steps?: readonly ProgressStep[];
  label?: string;
  startedAtMs?: number;
  indeterminate?: boolean;
  deepLinkPath: string;
  data: Record<string, string>;
  onlyAlertOnce: boolean;
  timeoutMs?: number;
}

function assembleSpec(input: BuildCoreInput): LiveProgressSpec {
  const percent = input.phase === 'completed' ? 100 : clampPercent(input.percent);
  const active = isActivePhase(input.phase);
  const badgeLabel = phaseLabel(input.phase);
  const progressText = progressReadoutFor(input.phase, percent, input.step, input.total);
  const shortCriticalText = shortCriticalTextFor(input.phase, percent, input.step, input.total);
  const cleanTitle = compactOneLine(input.title, 64) || 'Mighty Code';
  const cleanContent = cleanNotificationPreview(input.contentLine, 120) || t('phone.push.body.progress');
  const cleanLabel = input.label ? cleanNotificationPreview(input.label, 48) : undefined;
  // Avoid repeating `contentLine` verbatim in the expanded stage caption; fall back to localized phase summary.
  const distinctLabel =
    cleanLabel && cleanLabel.toLowerCase() !== cleanContent.toLowerCase() ? cleanLabel : undefined;
  const statusLine = `${badgeLabel} · ${cleanTitle}`;
  const accentColor = phaseAccentColor(input.phase);
  const tier = input.phase === 'waiting' ? 'attention' : active ? 'live' : 'work';
  const track = buildTrack(input.phase, percent, input.step, input.total, input.steps);

  const spec: LiveProgressSpec = {
    id: input.id,
    tag: LIVE_NOTIFICATION_TAG,
    groupId: hostGroupId(input.storageId),
    sortKey: sortKeyFor(tier, input.sessionId),
    channelId: input.channelId,
    shortCriticalText,
    title: cleanTitle,
    statusLine,
    badgeLabel,
    progressText,
    contentLine: cleanContent,
    subText: input.subText,
    stageStart: t('phone.push.stage.start'),
    stageCaption: stageCaptionFor(input.phase, percent, input.step, input.total, distinctLabel),
    stageEnd: t('phone.push.stage.end'),
    percent,
    phase: input.phase,
    accentColor,
    trackColor: COLOR_TRACK,
    segments: track.segments,
    milestones: track.milestones,
    steps: track.steps,
    hiddenBefore: track.hiddenBefore,
    hiddenAfter: track.hiddenAfter,
    trackPercent: track.trackPercent,
    indeterminate: input.indeterminate ?? false,
    ongoing: active,
    timeoutAfterMs: active ? (input.timeoutMs ?? LIVE_TIMEOUT_DEFAULT_MS) : 0,
    onlyAlertOnce: input.onlyAlertOnce,
    autoCancel: !active,
    requestPromotedOngoing: active,
    deepLink: buildDeepLink(input.deepLinkPath),
    data: input.data,
  };
  if (input.step !== undefined) spec.step = input.step;
  if (input.total !== undefined) spec.total = input.total;
  if (input.startedAtMs !== undefined && input.startedAtMs > 0) spec.startedAtMs = input.startedAtMs;
  return spec;
}

/** Transforms an encrypted `kind: "progress"` push message into a ready-to-render Uber progress spec. */
export function buildLiveProgressSpec(message: LivePushMessage, storageId: string): LiveProgressSpec {
  const { progress } = message;
  const startedAtMs = progress.startedAtMs ?? (Date.parse(message.at) || undefined);
  return assembleSpec({
    id: liveSlotId(storageId, message.sessionId),
    storageId,
    sessionId: message.sessionId,
    channelId: CHANNEL_LIVE,
    title: message.title,
    contentLine: message.summary || progress.label || t('phone.push.body.progress'),
    subText: subTextFor(message.hostName, message.workspace),
    phase: progress.phase,
    percent: progress.percent,
    step: progress.step,
    total: progress.total,
    steps: progress.steps,
    label: progress.label,
    startedAtMs,
    indeterminate: progress.indeterminate ?? false,
    deepLinkPath: notificationPath({ storageId, sessionId: message.sessionId, kind: 'completed' }),
    data: {
      storageId,
      sessionId: message.sessionId,
      kind: message.kind,
      phase: progress.phase,
      percent: String(clampPercent(progress.percent)),
    },
    onlyAlertOnce: true,
    timeoutMs: progress.timeoutMs,
  });
}

/**
 * Transforms a settled (`completed` / `failed`) or attention (`permission` / `question` / `plan`)
 * push message into its matching Uber progress track state for the session's live slot.
 */
export function buildSettledProgressSpec(
  message: PushMessage,
  storageId: string,
  previous?: Pick<PushProgress, 'percent' | 'step' | 'total' | 'startedAtMs' | 'steps'>,
): LiveProgressSpec {
  const isWaiting = message.kind === 'permission' || message.kind === 'question' || message.kind === 'plan';
  const phase: PushProgressPhase =
    message.kind === 'completed'
      ? 'completed'
      : message.kind === 'failed'
        ? 'failed'
        : isWaiting
          ? 'waiting'
          : 'stopped';
  const fallbackPercent =
    phase === 'completed'
      ? 100
      : message.progress?.percent ?? previous?.percent ?? defaultPercentForPhase(phase);
  const channelId = isWaiting ? CHANNEL_LIVE : CHANNEL_WORK;
  const fallbackBody =
    message.kind === 'completed'
      ? t('phone.push.body.completed')
      : message.kind === 'failed'
        ? t('phone.push.body.failed')
        : message.kind === 'permission'
          ? t('phone.push.body.permission')
          : message.kind === 'question'
            ? t('phone.push.body.question')
            : message.kind === 'plan'
              ? t('phone.push.body.plan')
              : t('phone.push.body.progress');

  return assembleSpec({
    id: liveSlotId(storageId, message.sessionId),
    storageId,
    sessionId: message.sessionId,
    channelId,
    title: message.title,
    contentLine: message.summary || message.progress?.label || fallbackBody,
    subText: subTextFor(message.hostName, message.workspace),
    phase,
    percent: fallbackPercent,
    step: message.progress?.step ?? previous?.step,
    total: message.progress?.total ?? previous?.total,
    // The steps go with the count they came with: a result that brings its own count brings its own steps.
    steps: message.progress?.total !== undefined ? message.progress.steps : previous?.steps,
    label: message.progress?.label,
    startedAtMs: message.progress?.startedAtMs ?? previous?.startedAtMs ?? (Date.parse(message.at) || undefined),
    indeterminate: false,
    deepLinkPath: notificationPath({ storageId, sessionId: message.sessionId, kind: message.kind }),
    data: {
      storageId,
      sessionId: message.sessionId,
      kind: message.kind,
      phase,
      percent: String(clampPercent(fallbackPercent)),
    },
    onlyAlertOnce: isWaiting,
  });
}

/** The panel's "3. " step number (`graph.step.title`), which is not part of what the step says. */
const ROW_NUMBER = /^\s*\d+\.\s+/;

/**
 * Every plan step from the host's progress panel rows: the rows are a window of the plan (each knows its place, `index`),
 * so steps before the first row are done and steps after the last are pending, of unknown kind. A row's kind comes from its
 * text without the step number (the host reads the same words for the push), its state from the row's.
 */
function stepsFromRows(rows: readonly MobileProgressRow[], hidden: number): ProgressStep[] {
  const firstIndex = rows[0]?.index;
  const before = typeof firstIndex === 'number' && Number.isInteger(firstIndex) && firstIndex > 0 ? Math.min(firstIndex, hidden) : 0;
  const steps: ProgressStep[] = [];
  for (let i = 0; i < before; i += 1) steps.push({ kind: 'work', state: 'done' });
  for (const row of rows) {
    const state = row.state === 'done' ? 'done' : row.state === 'current' || row.state === 'failed' ? 'current' : 'pending';
    steps.push({ kind: stepKindFromText(row.text.replace(ROW_NUMBER, '')), state });
  }
  const total = rows.length + hidden;
  while (steps.length < total) steps.push({ kind: 'work', state: 'pending' });
  return steps;
}

/**
 * Builds an Uber progress spec directly from a connected host's live `MobileSessionSummary`
 * (and optional `MobileSessionDetail` with exact Mighty progress steps). Returns null when the
 * session is not actively running or waiting on the user.
 */
export function buildLiveProgressFromSession(
  storageId: string,
  state: Pick<MobileState, 'hostName' | 'workspaces'>,
  session: MobileSessionSummary,
  detail?: MobileSessionDetail,
): LiveProgressSpec | null {
  const waitingCount = session.pendingPermissions + session.pendingQuestions;
  const isWaiting = waitingCount > 0;
  const isRunning = session.status === 'running';
  if (!isRunning && !isWaiting) return null;

  const workspaceName = state.workspaces.find((w) => w.id === session.workspaceId)?.name ?? '';
  let step: number | undefined;
  let total: number | undefined;
  let steps: ProgressStep[] | undefined;
  let label: string | undefined;
  let percent: number;
  let phase: PushProgressPhase;
  // What the card says: a todo label or the attention line, with secrets taken out. Tool activity and the session preview only
  // pick the phase, as on the host (they can hold a command line with a token).
  let contentLine = '';
  let phaseText = '';
  let startedAtMs: number | undefined;
  let indeterminate = false;

  const runs = detail?.mighty?.runs;
  let latestProgress = undefined;
  if (runs && runs.length > 0) {
    for (let i = runs.length - 1; i >= 0; i -= 1) {
      const run = runs[i];
      if (!run) continue;
      if (run.status !== 'running' && run.status !== 'waiting') break;
      if (run.progress) {
        latestProgress = run.progress;
        break;
      }
    }
  }
  let latestActivity: NonNullable<NonNullable<MobileSessionDetail['entries']>[number]['activity']> | undefined;
  let recentActivityCount = 0;
  if (detail?.entries) {
    for (let i = detail.entries.length - 1; i >= 0; i -= 1) {
      const entry = detail.entries[i];
      if (!entry) continue;
      if (entry.kind === 'user') break;
      if (entry.activity) {
        recentActivityCount += 1;
        if (latestActivity === undefined && entry.activity.summary.trim() !== '') {
          latestActivity = entry.activity;
        }
      }
    }
  }

  if (latestProgress && latestProgress.rows.length > 0) {
    const rows = latestProgress.rows;
    const hidden = Number.isFinite(latestProgress.hidden) ? Math.max(0, Math.floor(latestProgress.hidden)) : 0;
    const computedTotal = rows.length + hidden;
    const currentRow = rows.find((row) => row.state === 'current') ?? rows.find((row) => row.state === 'pending');
    steps = stepsFromRows(rows, hidden);
    const doneSteps = steps.filter((s) => s.state === 'done').length;
    const focus = steps.findIndex((s) => s.state === 'current');
    const next = focus >= 0 ? focus : steps.findIndex((s) => s.state === 'pending');
    total = computedTotal;
    step = next >= 0 ? next + 1 : computedTotal;
    percent = clampPercent(((doneSteps + (focus >= 0 ? 0.5 : 0)) / computedTotal) * 100);
    percent = Math.max(8, Math.min(95, percent));
    if (currentRow) {
      label = redactNotificationText(currentRow.text);
      contentLine = label;
    }
    phase = isWaiting ? 'waiting' : inferPhaseFromText(latestActivity?.summary || currentRow?.text || '');
    // When English words leave it at working, the kind of the step in progress picks the phase (as on the host); the
    // activity or the preview alone never does.
    const focusStep = next >= 0 ? steps[next] : undefined;
    if (phase === 'working' && focusStep) phase = phaseOfKind(focusStep.kind);
    startedAtMs = rows[0]?.startedAt;
  } else if (detail?.verify && (detail.verify.status === 'running' || detail.verify.status === 'repairing')) {
    phase = isWaiting ? 'waiting' : 'verifying';
    const maxRounds = detail.verify.maxRounds ?? 0;
    if (maxRounds > 0 && detail.verify.rounds > 0) {
      total = maxRounds;
      step = Math.min(maxRounds, detail.verify.rounds);
      percent = Math.max(68, Math.min(94, Math.round((step / maxRounds) * 94)));
    } else {
      percent = defaultPercentForPhase(phase);
    }
  } else {
    phaseText = latestActivity?.summary ?? session.preview?.text ?? '';
    const justStarted = !isWaiting && recentActivityCount === 0 && phaseText.trim() === '';
    phase = isWaiting ? 'waiting' : justStarted ? 'starting' : phaseText ? inferPhaseFromText(phaseText) : 'working';
    const glideBonus = Math.min(14, Math.min(12, recentActivityCount) * 2);
    percent = Math.min(94, defaultPercentForPhase(phase) + (justStarted ? 0 : glideBonus));
    indeterminate = !isWaiting;
  }

  if (isWaiting && session.attention?.text) {
    contentLine = redactNotificationText(session.attention.text);
  }
  if (!startedAtMs && detail?.elapsedSeconds !== undefined && Number.isFinite(detail.elapsedSeconds) && detail.elapsedSeconds > 0) {
    startedAtMs = Math.max(1, Date.now() - Math.round(detail.elapsedSeconds * 1000));
  }
  if (!startedAtMs) {
    const parsed = Date.parse(session.updatedAt);
    if (Number.isFinite(parsed) && parsed > 0) startedAtMs = parsed;
  }

  return assembleSpec({
    id: liveSlotId(storageId, session.id),
    storageId,
    sessionId: session.id,
    channelId: CHANNEL_LIVE,
    title: session.title,
    contentLine: contentLine || (isWaiting ? t('phone.push.body.permission') : t('phone.push.body.progress')),
    subText: subTextFor(state.hostName, workspaceName),
    phase,
    percent,
    step,
    total,
    steps,
    label,
    startedAtMs,
    indeterminate,
    deepLinkPath: notificationPath({
      storageId,
      sessionId: session.id,
      kind: isWaiting ? 'permission' : 'completed',
    }),
    data: {
      storageId,
      sessionId: session.id,
      kind: 'progress',
      phase,
      percent: String(percent),
    },
    onlyAlertOnce: true,
  });
}

const LOOP_PHASE_ORDER: Record<string, { phase: PushProgressPhase; basePercent: number }> = {
  prepare: { phase: 'starting', basePercent: 12 },
  build: { phase: 'working', basePercent: 42 },
  verify: { phase: 'verifying', basePercent: 72 },
  repair: { phase: 'working', basePercent: 60 },
  judge: { phase: 'verifying', basePercent: 86 },
  improve: { phase: 'finishing', basePercent: 92 },
  done: { phase: 'completed', basePercent: 100 },
};

/**
 * Builds an Uber multi-stop progress spec for a running Mighty Loop (using its exact criteria
 * pass count and loop phase: prepare -> build -> verify -> judge -> improve -> done).
 */
export function buildLiveProgressFromLoop(
  storageId: string,
  hostName: string,
  loop: MobileLoop,
): LiveProgressSpec | null {
  if (loop.state !== 'running') return null;

  const mapped = LOOP_PHASE_ORDER[loop.phase] ?? { phase: 'working' as PushProgressPhase, basePercent: 50 };
  const totalCriteria = loop.criteria.length;
  const passedCriteria = loop.criteria.filter((c) => c.status === 'passed').length;

  let step: number | undefined;
  let total: number | undefined;
  let percent = mapped.basePercent;

  if (totalCriteria > 0) {
    total = totalCriteria;
    step = Math.min(totalCriteria, passedCriteria + 1);
    const criteriaRatio = passedCriteria / totalCriteria;
    percent = clampPercent(Math.max(mapped.basePercent * 0.5, criteriaRatio * 85 + 10));
    percent = Math.min(96, Math.max(10, percent));
  } else if (loop.limits.maxIterations > 0 && loop.iterations.length > 0) {
    total = loop.limits.maxIterations;
    step = Math.min(total, loop.iterations.length);
    percent = Math.min(95, Math.max(12, Math.round((step / total) * 100)));
  }

  const runningCheck = loop.progress?.checks?.find((c) => c.state === 'running');
  const contentLine =
    runningCheck?.line ||
    runningCheck?.summary ||
    loop.progress?.step ||
    loop.goal ||
    t('phone.push.body.progress');
  const startedAtMs = loop.startedAt ? Date.parse(loop.startedAt) || undefined : undefined;
  const sessionKey = `loop:${loop.id}`;

  return assembleSpec({
    id: liveSlotId(storageId, sessionKey),
    storageId,
    sessionId: sessionKey,
    channelId: CHANNEL_LIVE,
    title: loop.title || loop.goal,
    contentLine,
    subText: subTextFor(hostName, loop.workspace ?? ''),
    phase: mapped.phase,
    percent,
    step,
    total,
    label: loop.progress?.step,
    startedAtMs,
    indeterminate: false,
    deepLinkPath: `/host/${encodeURIComponent(storageId)}/loop/${encodeURIComponent(loop.id)}`,
    data: {
      storageId,
      sessionId: loop.paneId,
      loopId: loop.id,
      kind: 'progress',
      phase: mapped.phase,
      percent: String(percent),
    },
    onlyAlertOnce: true,
  });
}

export function toNativeLiveProgressPayload(spec: LiveProgressSpec): NativeLiveProgressPayload {
  return {
    id: spec.id,
    tag: spec.tag,
    channelId: spec.channelId,
    title: spec.title,
    statusLine: spec.statusLine,
    badgeLabel: spec.badgeLabel,
    progressText: spec.progressText,
    contentLine: spec.contentLine,
    subText: spec.subText,
    shortCriticalText: spec.shortCriticalText,
    stageStart: spec.stageStart,
    stageCaption: spec.stageCaption,
    stageEnd: spec.stageEnd,
    percent: spec.percent,
    phase: spec.phase,
    accentColor: spec.accentColor,
    trackColor: spec.trackColor,
    segments: spec.segments,
    milestones: spec.milestones,
    steps: spec.steps.map((s) => ({ kind: s.kind, state: s.state })),
    hiddenBefore: spec.hiddenBefore,
    hiddenAfter: spec.hiddenAfter,
    trackPercent: spec.trackPercent,
    startedAtMs: spec.startedAtMs ?? 0,
    ongoing: spec.ongoing,
    timeoutAfterMs: spec.timeoutAfterMs,
    onlyAlertOnce: spec.onlyAlertOnce,
    autoCancel: spec.autoCancel,
    requestPromotedOngoing: spec.requestPromotedOngoing,
    groupId: spec.groupId,
    sortKey: spec.sortKey,
    deepLink: spec.deepLink,
  };
}

/** Stable comparison signature so redundant identical live updates never hit the native bridge. */
export function liveProgressSignature(spec: LiveProgressSpec): string {
  return JSON.stringify([
    spec.id,
    spec.channelId,
    spec.phase,
    spec.percent,
    spec.step ?? null,
    spec.total ?? null,
    stepsCode(spec.steps),
    spec.hiddenBefore,
    spec.hiddenAfter,
    spec.title,
    spec.contentLine,
    spec.stageCaption,
    spec.subText,
    spec.ongoing,
  ]);
}
