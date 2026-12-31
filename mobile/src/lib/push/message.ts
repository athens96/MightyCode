import { utf8Decode } from '@/api/relay/crypto';
import { parseStepsCode, type ProgressStep } from '@/lib/push/steps';

export const PUSH_KINDS = ['completed', 'failed', 'permission', 'question', 'plan', 'signin', 'budget'] as const;
export type PushKind = (typeof PUSH_KINDS)[number];
export const PUSH_BUTTONS = ['claude', 'antigravity', 'antigravityOnce', 'none'] as const;
export type PushButtons = (typeof PUSH_BUTTONS)[number];

/** Live work-in-progress push kind (not one of the 7 alert switches): registered only while Android's live card is on. */
export const PUSH_PROGRESS_KIND = 'progress' as const;
export type PushProgressKind = typeof PUSH_PROGRESS_KIND;
/**
 * MC-287: an iPhone whose Live Activity has a push token the relay holds: the host then sends it Live Activity updates through
 * the relay, which keep it current while the app is closed.
 */
export const PUSH_LIVE_ACTIVITY_KIND = 'liveActivity' as const;
export type PushLiveActivityKind = typeof PUSH_LIVE_ACTIVITY_KIND;
/**
 * MC-566: a request this phone was told about no longer waits (answered anywhere, withdrawn, or its pane closed): shows nothing,
 * and takes that request's notification down.
 */
export const PUSH_RESOLVED_KIND = 'resolved' as const;
export type PushResolvedKind = typeof PUSH_RESOLVED_KIND;
/** A `resolved` push's id is this before the id of the request's own push. */
const RESOLVED_PREFIX = `${PUSH_RESOLVED_KIND}:`;
/** What the id of a request's push (a permission, a question, a plan) starts with: `request:<runId>:<requestId>`. */
export const REQUEST_PREFIX = 'request:';
/**
 * MC-580: what the id of an alert that waits for an answer but is no pane's request starts with (a loop's question, a bot's
 * approval): `host:wait:<key>`. The computer takes it down like a request's.
 */
const WAIT_PREFIX = 'host:wait:';

/** MC-582: the key of a waiting alert's push id, as the computer's list of what waits (`MobileState.waits`) names it. */
export function waitKeyOf(id: string): string | undefined {
  return id.startsWith(WAIT_PREFIX) ? id.slice(WAIT_PREFIX.length) : undefined;
}

/** Whether a push's id is one a `resolved` push may take down. */
export function waitsForAnswer(id: string): boolean {
  return id.startsWith(REQUEST_PREFIX) || id.startsWith(WAIT_PREFIX);
}

/**
 * What `/m1/push/register` may ask for: the alert kinds, `progress` while the live card is on, `liveActivity`, and `resolved`.
 */
export type RegisterKind = PushKind | PushProgressKind | PushLiveActivityKind | PushResolvedKind;

/** The shortest and longest time the host may ask a live card to stay up without hearing from it. */
export const LIVE_TIMEOUT_MIN_MS = 60_000;
export const LIVE_TIMEOUT_MAX_MS = 30 * 60_000;
/** A live card's lifetime when the host says nothing: it then goes away on its own if the host stops sending. */
export const LIVE_TIMEOUT_DEFAULT_MS = 10 * 60_000;

export const PUSH_PROGRESS_PHASES = [
  'starting',
  'analyzing',
  'working',
  'verifying',
  'waiting',
  'finishing',
  'completed',
  'failed',
  'stopped',
] as const;
export type PushProgressPhase = (typeof PUSH_PROGRESS_PHASES)[number];

/** Live progress metadata attached to an active or settled push notification. */
export interface PushProgress {
  /** Normalized completion 0..100 (integer). */
  percent: number;
  /** Semantic workflow phase driving the Uber/KakaoMap track color, badge, and milestones. */
  phase: PushProgressPhase;
  /** Current 1-based step index when known (e.g., todo or loop step). */
  step?: number;
  /** Total steps when known (>= step). */
  total?: number;
  /** Short stage/step label (<= 80 Unicode scalars). */
  label?: string;
  /** Run start epoch ms (powers Android live chronometer). */
  startedAtMs?: number;
  /** True when the exact percentage is inferred from workflow phase rather than counted steps. */
  indeterminate?: boolean;
  /** Strictly increasing per session (the host's send time): an update not newer than one applied is dropped. */
  seq?: number;
  /** How long the card may stay up without a newer update (clamped to `LIVE_TIMEOUT_MIN_MS..LIVE_TIMEOUT_MAX_MS`). */
  timeoutMs?: number;
  /**
   * Each plan step's kind and state, from the host's steps code (`steps.ts`); only with `step` and `total`, and only when
   * the code has `total` characters. A code that is not a string, too long or the wrong length is left out, not refused.
   */
  steps?: ProgressStep[];
  /**
   * MC-284: the names of up to `MAX_PROGRESS_LABELS` consecutive plan steps, from the 0-based plan index `labelsFrom` (a name may
   * be ""). Only with `step` and `total`, and only when they fit in the plan; anything else is left out, not refused.
   */
  labelsFrom?: number;
  labels?: string[];
}

/** MC-284: what a finished or failed run changed: how many files, and the first few names. */
export interface PushChanges {
  /** 1..9999 changed files. */
  count: number;
  /** At most `MAX_CHANGED_FILES` names, each at most 60 characters. */
  files: string[];
}

/**
 * MC-569: what a notification needs to answer a question in place. A host adds it only when one question waits that takes one
 * choice or typed text; several questions, or one that takes several choices, are answered in the app.
 */
export interface PushAsk {
  requestId: string;
  runId: string;
  /** The first choices' labels, at most `MAX_ASK_OPTIONS`, shortened by the host: only to show. A choice is sent by its place. */
  options: string[];
  /** How many choices the question has. */
  count: number;
}

/** The plaintext a host seals (native/macos/Sources/MightyCore/Remote/MobilePush.swift MobilePushMessage). */
export interface PushMessage {
  v: 1;
  id: string;
  kind: PushKind;
  hostId: string;
  hostName: string;
  workspace: string;
  title: string;
  summary: string;
  sessionId: string;
  permission?: { requestId: string; runId: string; buttons: PushButtons };
  /** On a question only (MC-569); absent from older hosts. */
  ask?: PushAsk;
  progress?: PushProgress;
  /** On a completed or failed result only (MC-284); absent from older hosts. */
  changes?: PushChanges;
  /** MC-433: the computer's summary for the home-screen widget (checked where it is used); absent from older hosts. */
  widget?: Record<string, unknown>;
  at: string;
}

/** A live work-in-progress update sealed with the same v1 push envelope. */
export interface LivePushMessage {
  v: 1;
  id: string;
  kind: PushProgressKind;
  hostId: string;
  hostName: string;
  workspace: string;
  title: string;
  summary: string;
  sessionId: string;
  progress: PushProgress;
  /** MC-433: as on an alert. */
  widget?: Record<string, unknown>;
  at: string;
}

/** MC-566: which request's (or, MC-580, which waiting alert's) notification to take down. */
export interface ResolvedPushMessage {
  v: 1;
  id: string;
  kind: PushResolvedKind;
  hostId: string;
  hostName: string;
  workspace: string;
  title: string;
  summary: string;
  sessionId: string;
  /** The id of the push that told of the request. */
  requestPushId: string;
  /** MC-433: as on an alert. */
  widget?: Record<string, unknown>;
  at: string;
}

export type AnyPushMessage = PushMessage | LivePushMessage | ResolvedPushMessage;

type TextField = 'id' | 'hostId' | 'hostName' | 'workspace' | 'title' | 'summary' | 'sessionId' | 'at';

/** Longest value in characters (Unicode scalars, as the host clips: 80 for names and titles, 200 for the summary). */
const LIMITS: Record<TextField, number> = {
  id: 300, hostId: 128, hostName: 80, workspace: 80, title: 80, summary: 200, sessionId: 128, at: 40,
};

const MAX_PROGRESS_LABEL = 80;
const MAX_STEP_COUNT = 1_000;
/** The most step names one update carries, and the longest name. */
export const MAX_PROGRESS_LABELS = 5;
const MAX_STEP_LABEL = 40;
/** The most changed file names a result carries, and the longest name. */
export const MAX_CHANGED_FILES = 3;
const MAX_CHANGED_FILE = 60;
const MAX_CHANGED_COUNT = 9_999;
/** The most choices a question's push names, and the longest name. */
export const MAX_ASK_OPTIONS = 3;
const MAX_ASK_LABEL = 40;
const MAX_ASK_COUNT = 1_000;

function text(value: unknown, limit: number): value is string {
  return typeof value === 'string' && [...value].length <= limit;
}

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
}

function finiteInt(value: unknown, min: number, max: number): number | null {
  if (typeof value !== 'number' || !Number.isFinite(value) || !Number.isInteger(value)) return null;
  return value >= min && value <= max ? value : null;
}

export function parsePushProgress(value: unknown): PushProgress | null {
  const p = record(value);
  if (!p) return null;
  const percent = finiteInt(p['percent'], 0, 100);
  const phase = p['phase'];
  if (percent === null || !PUSH_PROGRESS_PHASES.includes(phase as PushProgressPhase)) return null;
  const parsed: PushProgress = { percent, phase: phase as PushProgressPhase };

  if (p['step'] !== undefined || p['total'] !== undefined) {
    const total = finiteInt(p['total'], 1, MAX_STEP_COUNT);
    const step = finiteInt(p['step'], 0, total ?? MAX_STEP_COUNT);
    if (total === null || step === null) return null;
    parsed.step = step;
    parsed.total = total;
  }
  if (p['label'] !== undefined) {
    if (!text(p['label'], MAX_PROGRESS_LABEL)) return null;
    if (p['label'] !== '') parsed.label = p['label'];
  }
  if (p['startedAtMs'] !== undefined) {
    if (typeof p['startedAtMs'] !== 'number' || !Number.isFinite(p['startedAtMs']) || p['startedAtMs'] <= 0) {
      return null;
    }
    parsed.startedAtMs = Math.floor(p['startedAtMs']);
  }
  if (p['indeterminate'] !== undefined) {
    if (typeof p['indeterminate'] !== 'boolean') return null;
    parsed.indeterminate = p['indeterminate'];
  }
  if (p['seq'] !== undefined) {
    if (typeof p['seq'] !== 'number' || !Number.isSafeInteger(p['seq']) || p['seq'] <= 0) return null;
    parsed.seq = p['seq'];
  }
  if (p['timeoutMs'] !== undefined) {
    if (typeof p['timeoutMs'] !== 'number' || !Number.isFinite(p['timeoutMs'])) return null;
    parsed.timeoutMs = Math.min(LIVE_TIMEOUT_MAX_MS, Math.max(LIVE_TIMEOUT_MIN_MS, Math.floor(p['timeoutMs'])));
  }
  if (p['steps'] !== undefined && parsed.total !== undefined) {
    const steps = parseStepsCode(p['steps']);
    if (steps !== undefined && steps.length === parsed.total) parsed.steps = steps;
  }
  if (parsed.total !== undefined) {
    const from = finiteInt(p['labelsFrom'], 0, parsed.total - 1);
    const labels = p['labels'];
    if (
      from !== null &&
      Array.isArray(labels) &&
      labels.length >= 1 &&
      labels.length <= MAX_PROGRESS_LABELS &&
      from + labels.length <= parsed.total &&
      labels.every((label) => text(label, MAX_STEP_LABEL))
    ) {
      parsed.labelsFrom = from;
      parsed.labels = labels as string[];
    }
  }
  return parsed;
}

/** A result's changes, or undefined for anything malformed (the result itself still shows). */
export function parsePushChanges(value: unknown): PushChanges | undefined {
  const c = record(value);
  if (!c) return undefined;
  const count = finiteInt(c['count'], 1, MAX_CHANGED_COUNT);
  const files = c['files'];
  if (count === null || !Array.isArray(files) || files.length > MAX_CHANGED_FILES) return undefined;
  if (!files.every((file) => text(file, MAX_CHANGED_FILE) && file !== '')) return undefined;
  return { count, files: files as string[] };
}

/** A question's choices, or undefined for anything malformed (the question itself still shows). */
export function parsePushAsk(value: unknown): PushAsk | undefined {
  const a = record(value);
  if (!a || !text(a['requestId'], 128) || !text(a['runId'], 128) || a['requestId'] === '') return undefined;
  const options = a['options'];
  const count = finiteInt(a['count'], 0, MAX_ASK_COUNT);
  if (count === null || !Array.isArray(options) || options.length !== Math.min(count, MAX_ASK_OPTIONS)) return undefined;
  if (!options.every((option) => text(option, MAX_ASK_LABEL) && option.trim() !== '')) return undefined;
  return { requestId: a['requestId'], runId: a['runId'], options: options as string[], count };
}

/** The request a permission, question or plan push is about, from its id (`request:<runId>:<requestId>`). */
export function requestOf(message: Pick<PushMessage, 'id'>): { requestId: string; runId: string } | undefined {
  if (!message.id.startsWith(REQUEST_PREFIX)) return undefined;
  const rest = message.id.slice(REQUEST_PREFIX.length);
  const cut = rest.indexOf(':');
  if (cut < 0 || cut === rest.length - 1) return undefined;
  return { runId: rest.slice(0, cut), requestId: rest.slice(cut + 1) };
}

function parseCommonFields(m: Record<string, unknown>): Omit<PushMessage, 'kind' | 'permission' | 'progress'> | null {
  if (m['v'] !== 1) return null;
  for (const [key, limit] of Object.entries(LIMITS)) if (!text(m[key], limit)) return null;
  if (m['id'] === '' || m['sessionId'] === '') return null;
  return {
    v: 1,
    id: m['id'] as string,
    hostId: m['hostId'] as string,
    hostName: m['hostName'] as string,
    workspace: m['workspace'] as string,
    title: m['title'] as string,
    summary: m['summary'] as string,
    sessionId: m['sessionId'] as string,
    at: m['at'] as string,
  };
}

/**
 * Parses a standard event push (`PushMessage`), a live progress update (`LivePushMessage`) or a `ResolvedPushMessage`.
 * Returns null for anything malformed, mistyped, oversized, or carrying an unknown kind.
 */
export function parseAnyPushMessage(bytes: Uint8Array): AnyPushMessage | null {
  let value: unknown;
  try {
    value = JSON.parse(utf8Decode(bytes));
  } catch {
    return null;
  }
  const m = record(value);
  if (!m) return null;
  const common = parseCommonFields(m);
  if (!common) return null;

  if (m['kind'] === PUSH_PROGRESS_KIND) {
    if ('permission' in m) return null;
    const progress = parsePushProgress(m['progress']);
    if (!progress) return null;
    const live: LivePushMessage = { ...common, kind: PUSH_PROGRESS_KIND, progress };
    const widget = record(m['widget']);
    if (widget) live.widget = widget;
    return live;
  }

  if (m['kind'] === PUSH_RESOLVED_KIND) {
    const requestPushId = common.id.slice(RESOLVED_PREFIX.length);
    if (!common.id.startsWith(RESOLVED_PREFIX) || !waitsForAnswer(requestPushId)) return null;
    const resolved: ResolvedPushMessage = { ...common, kind: PUSH_RESOLVED_KIND, requestPushId };
    const widget = record(m['widget']);
    if (widget) resolved.widget = widget;
    return resolved;
  }

  if (!PUSH_KINDS.includes(m['kind'] as PushKind)) return null;
  const message: PushMessage = { ...common, kind: m['kind'] as PushKind };
  const hasPermission = 'permission' in m;
  if (hasPermission !== (message.kind === 'permission')) return null;
  if (hasPermission) {
    const p = record(m['permission']);
    if (!p || !text(p['requestId'], 128) || !text(p['runId'], 128) || !PUSH_BUTTONS.includes(p['buttons'] as PushButtons)) return null;
    message.permission = { requestId: p['requestId'], runId: p['runId'], buttons: p['buttons'] as PushButtons };
  }
  if (message.kind === 'question') {
    const ask = parsePushAsk(m['ask']);
    if (ask !== undefined) message.ask = ask;
  }
  if ('progress' in m && m['progress'] !== undefined) {
    const progress = parsePushProgress(m['progress']);
    if (progress !== null) message.progress = progress;
  }
  if (message.kind === 'completed' || message.kind === 'failed') {
    const changes = parsePushChanges(m['changes']);
    if (changes !== undefined) message.changes = changes;
  }
  const widget = record(m['widget']);
  if (widget) message.widget = widget;
  return message;
}

/**
 * The message, or null for anything the phone cannot show safely: another version, an unknown
 * kind or buttons, a missing, mistyped or too long field, an empty id or session, or a permission
 * block on anything but a permission (and a permission without one). Such a push is dropped.
 */
export function parsePushMessage(bytes: Uint8Array): PushMessage | null {
  const parsed = parseAnyPushMessage(bytes);
  if (parsed === null || parsed.kind === PUSH_PROGRESS_KIND || parsed.kind === PUSH_RESOLVED_KIND) return null;
  return parsed;
}
