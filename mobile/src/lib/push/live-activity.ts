import { Platform, TurboModuleRegistry } from 'react-native';

import { t } from '@/lib/i18n';
import { liveProgressSettings, type LiveCardLayout } from '@/lib/push/live-progress-settings';
import type { LiveActionTarget, LiveProgressSpec } from '@/lib/push/live-progress';

/**
 * The iPhone's live progress card (MC-286, MC-307): one Live Activity for the phone, on the lock screen and in the
 * Dynamic Island, drawn by the MightyLiveActivity widget extension (modules/live-progress/widget) from the state below.
 * It holds every running task: one task is a task card with its step list, several are a dashboard with a row each, and
 * the first task (the one waiting for the user, else the one already in front, else the one that moved last) is the one
 * the Dynamic Island shows. The app starts, updates and ends it itself while it runs (in front, or woken by a silent
 * push); iOS starts one only while the app is in front, and a started one takes the later tasks as rows.
 */

/** One step row of the first task's list: d done, c current, p pending, f failed. */
export interface LiveActivityRow {
  label: string;
  state: 'd' | 'c' | 'p' | 'f';
}

/** One task, as `MightyLiveActivityAttributes.LiveTask` in modules/live-progress/ios decodes it. */
export interface LiveActivityTask {
  /** The card's slot (`live:<storageId>:<sessionId>`). */
  id: string;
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
  /** The first task only: the short step list (one done step, the current one, the next two). */
  rows?: LiveActivityRow[];
  /** "+N단계 더" after the list. */
  rowsMore?: string;
  /** A waiting task's answer buttons (iOS 17+ runs them in place), and what they act on. */
  actions?: Array<{ id: string; title: string }>;
  target?: LiveActionTarget;
  /** What a button did, in place of the question ("보내는 중…", "허용함"). */
  note?: string;
}

/** `MightyLiveActivityAttributes.ContentState`: the module takes it as JSON. */
export interface LiveActivityState {
  /** In the order drawn: waiting, running, settled; the first one is the Dynamic Island's. */
  tasks: LiveActivityTask[];
  /** "작업 4개 · 확인 필요 1" over the dashboard. */
  summary: string;
  /** Tasks left out of `tasks`, and the words for them ("+2개 더"; empty when none). */
  more: number;
  moreLine: string;
  /** MC-569: one board of every task; otherwise the first task's card with the others under it. */
  board?: boolean;
}

/** The one Live Activity's slot. */
export const LIVE_ACTIVITY_SLOT = 'mighty-live';
/** The longest plan drawn as one cell per step; a longer one is a plain bar. */
export const MAX_ACTIVITY_SEGMENTS = 40;
/** Rows the dashboard draws: the lock screen card is at most 160 points high. */
export const MAX_ACTIVITY_ROWS = 3;
/** How long a completed or failed run's result stays on the lock screen. */
export const LIVE_ACTIVITY_RESULT_DISMISS_SEC = 5 * 60;
/**
 * ActivityKit takes a state of at most 4 KB, and the module encodes it again (escaping every `/`), so the JSON sent stays
 * well under it.
 */
export const MAX_ACTIVITY_STATE_BYTES = 3300;
/** Text lengths kept, for the same limit. */
const MAX_TITLE = 60;
const MAX_LINE = 90;
const MAX_LABEL = 40;

/** Buttons iOS runs in place; it has no text field there, so 직접 쓰기 stays in the app. */
const ANSWERS: readonly string[] = ['allow', 'deny', 'once', 'always', 'option0', 'option1', 'option2'];

type StepRowState = 'done' | 'current' | 'pending' | 'failed';

const SEGMENT: Record<StepRowState, LiveActivityRow['state']> = { done: 'd', current: 'c', pending: 'p', failed: 'f' };

function clip(value: string, max: number): string {
  const chars = Array.from(value);
  return chars.length <= max ? value : `${chars.slice(0, max - 1).join('')}…`;
}

/** One character per plan step: the shown window of steps with the steps before it done and after it pending. */
function segmentsFor(spec: LiveProgressSpec): string {
  const shown = spec.steps ?? [];
  if (shown.length === 0) return '';
  const count = spec.hiddenBefore + shown.length + spec.hiddenAfter;
  if (count > MAX_ACTIVITY_SEGMENTS) return '';
  if (spec.phase === 'completed') {
    return 'd'.repeat(spec.hiddenBefore) + shown.map(step => step.state === 'failed' ? 'f' : 'd').join('') + 'd'.repeat(spec.hiddenAfter);
  }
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

/** One task of the Live Activity, for a card the app built (from a push or from the connected host's own state). */
export function liveActivityTaskFor(spec: LiveProgressSpec): LiveActivityTask {
  const rows = spec.stepRows;
  const currentAt = rows.findIndex((row) => row.state === 'current' || row.state === 'failed');
  const currentRow = currentAt >= 0 ? rows[currentAt] : undefined;
  const nextRow = rows.slice(currentAt + 1).find((row) => row.state === 'pending');
  const settled = spec.phase === 'completed' || spec.phase === 'failed';
  const waiting = spec.phase === 'waiting';
  const { index, total } = stepCount(spec);
  const task: LiveActivityTask = {
    id: spec.id,
    title: clip(spec.title, MAX_TITLE),
    hostName: clip(spec.subText, MAX_TITLE),
    stepTitle: clip(spec.stepTitle || currentRow?.label || spec.contentLine, MAX_TITLE),
    stepIndex: index,
    stepTotal: total,
    percent: spec.percent,
    phase: spec.phase,
    segments: segmentsFor(spec),
    contentLine: clip((waiting && spec.question) || spec.contentLine, MAX_LINE),
    startedAtMs: spec.startedAtMs ?? 0,
    waiting,
    deepLink: spec.deepLink,
  };
  if (currentAt >= 0 && nextRow && !settled) task.nextTitle = clip(nextRow.label, MAX_LABEL);
  if (settled) task.resultLine = clip(spec.resultLine || spec.contentLine, MAX_LINE);
  if (!settled && !waiting && rows.length > 0) {
    task.rows = rows.map((row) => ({ label: clip(row.label, MAX_LABEL), state: SEGMENT[row.state] ?? 'p' }));
    if (spec.stepRowsMore > 0) task.rowsMore = t('phone.push.progress.more', { count: String(spec.stepRowsMore) });
  }
  const answers = waiting ? spec.actions.filter((action) => ANSWERS.includes(action.id)) : [];
  if (answers.length > 0 && spec.target.requestId) {
    task.actions = answers.map((action) => ({ id: action.id, title: action.title }));
    task.target = { ...spec.target };
  }
  return task;
}

interface BoardEntry {
  task: LiveActivityTask;
  /** When the app last changed the task (ms); 0 for a task read back from the activity. */
  updatedAt: number;
  /** When it completed or failed; it leaves the board `LIVE_ACTIVITY_RESULT_DISMISS_SEC` later. */
  settledAt?: number;
  /** First seen: keeps rows in place while they run. */
  order: number;
}

function tier(task: LiveActivityTask): number {
  if (task.waiting && task.note === undefined) return 0;
  if (task.phase === 'completed' || task.phase === 'failed') return 2;
  return 1;
}

/**
 * The tasks of the phone's Live Activity. It lives as long as the JS runtime; after a relaunch it is read back from the
 * activity itself (`currentState`), so a task woken by a later push joins the ones already shown.
 */
class LiveBoard {
  private readonly entries = new Map<string, BoardEntry>();
  private front: string | null = null;
  private nextOrder = 0;
  private seeded = false;

  get size(): number {
    return this.entries.size;
  }

  has(id: string): boolean {
    return this.entries.has(id);
  }

  task(id: string): LiveActivityTask | undefined {
    return this.entries.get(id)?.task;
  }

  /** Takes the tasks the activity shows now, once, before the first change. */
  seed(state: LiveActivityState | null): void {
    if (this.seeded) return;
    this.seeded = true;
    for (const task of state?.tasks ?? []) {
      if (typeof task?.id !== 'string' || this.entries.has(task.id)) continue;
      const settled = task.phase === 'completed' || task.phase === 'failed';
      this.entries.set(task.id, { task, updatedAt: 0, order: this.nextOrder++, ...(settled ? { settledAt: Date.now() } : {}) });
    }
    this.front = state?.tasks?.[0]?.id ?? null;
  }

  put(task: LiveActivityTask, now: number): void {
    const prior = this.entries.get(task.id);
    const settled = task.phase === 'completed' || task.phase === 'failed';
    this.entries.set(task.id, {
      task,
      updatedAt: now,
      order: prior?.order ?? this.nextOrder++,
      ...(settled ? { settledAt: prior?.settledAt ?? now } : {}),
    });
  }

  /** Changes a task in place (a button's note), without making it the one that moved last. */
  patch(id: string, change: (task: LiveActivityTask) => LiveActivityTask): boolean {
    const entry = this.entries.get(id);
    if (!entry) return false;
    entry.task = change(entry.task);
    return true;
  }

  remove(id: string): void {
    this.entries.delete(id);
    if (this.front === id) this.front = null;
  }

  clear(): void {
    this.entries.clear();
    this.front = null;
  }

  /** Drops results shown long enough. */
  prune(now: number): void {
    for (const [id, entry] of this.entries) {
      if (entry.settledAt !== undefined && now - entry.settledAt >= LIVE_ACTIVITY_RESULT_DISMISS_SEC * 1000) this.remove(id);
    }
  }

  /**
   * The state to draw, or null when no task is left. The first task is the one in front: a waiting one, else the one
   * already in front, else the one the app changed last (as Android picks its one Live Update, MC-306).
   */
  state(): LiveActivityState | null {
    const all = [...this.entries.values()];
    if (all.length === 0) return null;
    const pick = [...all].sort(
      (a, b) =>
        tier(a.task) - tier(b.task) ||
        Number(b.task.id === this.front) - Number(a.task.id === this.front) ||
        b.updatedAt - a.updatedAt,
    )[0]!;
    this.front = pick.task.id;
    const ordered = all.sort(
      (a, b) =>
        Number(b.task.id === this.front) - Number(a.task.id === this.front) || tier(a.task) - tier(b.task) || a.order - b.order,
    );
    const tasks = ordered.slice(0, MAX_ACTIVITY_ROWS).map(({ task }, index) => {
      if (index === 0) return task;
      const { rows: _rows, rowsMore: _more, ...rest } = task;
      return rest;
    });
    const more = ordered.length - tasks.length;
    const attention = ordered.filter(({ task }) => tier(task) === 0).length;
    if (liveProgressSettings.get().layout === 'board') {
      const failed = ordered.filter(({ task }) => task.phase === 'failed').length;
      const done = ordered.filter(({ task }) => tier(task) === 2).length - failed;
      const summary = (
        [
          [attention, t('phone.push.board.waiting', { count: String(attention) })],
          [ordered.length - attention - done - failed, t('phone.push.board.running', { count: String(ordered.length - attention - done - failed) })],
          [done, t('phone.push.board.done', { count: String(done) })],
          [failed, t('phone.push.board.failed', { count: String(failed) })],
        ] as const
      )
        .filter(([count]) => count > 0)
        .map(([, words]) => words)
        .join(' · ');
      return { tasks, summary, more, moreLine: more > 0 ? t('phone.push.group.more', { count: String(more) }) : '', board: true };
    }
    const summary = [
      t('phone.push.group.tasks', { count: String(ordered.length) }),
      ...(attention > 0 ? [t('phone.push.group.attention', { count: String(attention) })] : []),
    ].join(' · ');
    return { tasks, summary, more, moreLine: more > 0 ? t('phone.push.group.more', { count: String(more) }) : '' };
  }

  /** Whether every task ended: the activity then ends too, showing the results for a few minutes. */
  settled(): boolean {
    return [...this.entries.values()].every(({ task }) => tier(task) === 2);
  }

  /** The longest time without an update after which the activity reads stale: the running cards' timeouts. */
  staleAfterSec(timeouts: Map<string, number>): number {
    let longest = 0;
    for (const id of this.entries.keys()) longest = Math.max(longest, timeouts.get(id) ?? 0);
    return longest;
  }
}

interface MightyLiveActivityNativeModule {
  isLiveActivitySupported(): boolean;
  startOrUpdateActivity(id: string, state: string, staleAfterSec: number): Promise<boolean>;
  endActivity(id: string, finalState: string | null, dismissAfterSec: number): Promise<boolean>;
  endAll(): Promise<boolean>;
  currentState?(id: string): string | null;
  startActionDelivery?(): void;
  finishAction?(token: string): void;
  setRemoteConfig?(json: string): boolean;
  startTokenDelivery?(): void;
  addListener?(event: string, listener: (event: Record<string, unknown>) => void): { remove(): void };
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

/** Whether this iPhone can show Live Activities now (iOS 16.4+, a build with the widget, and the user allows them). */
export function isLiveActivitySupported(): boolean {
  const mod = nativeModule();
  if (!mod || typeof mod.isLiveActivitySupported !== 'function') return false;
  try {
    return mod.isLiveActivitySupported() === true;
  } catch {
    return false;
  }
}

const board = new LiveBoard();
/** Each running card's timeout in seconds (the activity reads stale after the longest one without an update). */
const timeouts = new Map<string, number>();
/** Changes go to the module one at a time, in order. */
let queue: Promise<unknown> = Promise.resolve();

function serial<T>(work: () => Promise<T>): Promise<T> {
  const run = queue.then(work, work);
  queue = run.catch(() => undefined);
  return run;
}

function readState(mod: MightyLiveActivityNativeModule): LiveActivityState | null {
  if (typeof mod.currentState !== 'function') return null;
  try {
    const json = mod.currentState(LIVE_ACTIVITY_SLOT);
    if (typeof json !== 'string' || json === '') return null;
    const state = JSON.parse(json) as LiveActivityState;
    return Array.isArray(state?.tasks) ? state : null;
  } catch {
    return null;
  }
}

function utf8Bytes(text: string): number {
  let bytes = 0;
  for (const char of text) {
    const code = char.codePointAt(0) ?? 0;
    bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return bytes;
}

/**
 * The state as JSON within `MAX_ACTIVITY_STATE_BYTES`: the other tasks lose their second lines first, then the first
 * task its step list, then the last rows go to "+N개 더".
 */
export function fitActivityState(state: LiveActivityState): string {
  let next: LiveActivityState = state;
  const steps: Array<(s: LiveActivityState) => LiveActivityState | null> = [
    (s) => ({
      ...s,
      tasks: s.tasks.map((task, index) => {
        if (index === 0) return task;
        const { nextTitle: _next, ...rest } = task;
        return { ...rest, contentLine: '', hostName: '' };
      }),
    }),
    (s) => {
      const [first, ...others] = s.tasks;
      if (!first) return null;
      const { rows: _rows, rowsMore: _more, ...rest } = first;
      return { ...s, tasks: [rest, ...others] };
    },
  ];
  let json = JSON.stringify(next);
  for (const step of steps) {
    if (utf8Bytes(json) <= MAX_ACTIVITY_STATE_BYTES) return json;
    next = step(next) ?? next;
    json = JSON.stringify(next);
  }
  while (utf8Bytes(json) > MAX_ACTIVITY_STATE_BYTES && next.tasks.length > 1) {
    const more = next.more + 1;
    next = { ...next, tasks: next.tasks.slice(0, -1), more, moreLine: t('phone.push.group.more', { count: String(more) }) };
    json = JSON.stringify(next);
  }
  return json;
}

/**
 * Draws the board: running or waiting tasks start or update the activity (stale after the longest timeout); when every
 * task ended it ends, showing the results for a few minutes; with no task left it ends at once.
 */
async function draw(mod: MightyLiveActivityNativeModule): Promise<boolean> {
  board.prune(Date.now());
  const state = board.state();
  if (state === null) return (await mod.endActivity(LIVE_ACTIVITY_SLOT, null, 0)) === true;
  const json = fitActivityState(state);
  if (board.settled()) return (await mod.endActivity(LIVE_ACTIVITY_SLOT, json, LIVE_ACTIVITY_RESULT_DISMISS_SEC)) === true;
  return (await mod.startOrUpdateActivity(LIVE_ACTIVITY_SLOT, json, board.staleAfterSec(timeouts))) === true;
}

/**
 * Shows a card on the Live Activity: a running or waiting run is a task on it, a completed or failed one shows its
 * result for a few minutes, a stopped one leaves. True when the activity shows it (or showed the result as it ended).
 */
export async function showLiveActivity(spec: LiveProgressSpec): Promise<boolean> {
  const mod = nativeModule();
  if (!mod) return false;
  return serial(async () => {
    try {
      board.seed(readState(mod));
      if (spec.phase === 'stopped') {
        const had = board.has(spec.id);
        board.remove(spec.id);
        timeouts.delete(spec.id);
        return (await draw(mod)) && had;
      }
      board.put(liveActivityTaskFor(spec), Date.now());
      const ongoing = spec.phase !== 'completed' && spec.phase !== 'failed';
      if (ongoing && spec.timeoutAfterMs > 0) timeouts.set(spec.id, Math.round(spec.timeoutAfterMs / 1000));
      else timeouts.delete(spec.id);
      return await draw(mod);
    } catch {
      return false;
    }
  });
}

/** Draws the shown tasks again (the layout changed). */
export async function redrawLiveActivity(): Promise<void> {
  const mod = nativeModule();
  if (!mod) return;
  await serial(async () => {
    try {
      board.seed(readState(mod));
      if (board.size > 0) await draw(mod);
    } catch {
      // The next update draws it.
    }
  });
}

/** Takes one task off the Live Activity (it ends with the last one). */
export async function endLiveActivity(id: string): Promise<void> {
  const mod = nativeModule();
  if (!mod) return;
  await serial(async () => {
    try {
      board.seed(readState(mod));
      if (!board.has(id)) return;
      board.remove(id);
      timeouts.delete(id);
      await draw(mod);
    } catch {
      // Best-effort: iOS ends a forgotten activity itself after eight hours.
    }
  });
}

/** Ends the Live Activity (the switch went off). */
export async function endAllLiveActivities(): Promise<void> {
  const mod = nativeModule();
  board.clear();
  timeouts.clear();
  if (!mod) return;
  await serial(async () => {
    try {
      await mod.endAll();
    } catch {
      // Best-effort, as above.
    }
  });
}

/**
 * MC-307: what a button on the activity did, in place of the waiting task's question. `busy` shows the note while the
 * answer is on its way (the buttons hide); `keep` puts it under the question and leaves the buttons (pressing again can
 * help); `done` replaces the question and drops the buttons. With `requestId`, only a task asking about that request
 * changes. `resolved` is `done` for an answer given elsewhere: a task that already says what this phone sent keeps saying it.
 */
export async function noteLiveActivityTask(
  id: string,
  note: string,
  mode: 'busy' | 'keep' | 'done' | 'resolved',
  requestId?: string,
): Promise<void> {
  const mod = nativeModule();
  if (!mod) return;
  await serial(async () => {
    try {
      board.seed(readState(mod));
      // Only the task still asking about this request: a newer update may already have moved it on.
      if (requestId !== undefined && board.task(id)?.target?.requestId !== requestId) return;
      if (mode === 'resolved' && board.task(id)?.note !== undefined) return;
      const changed = board.patch(id, (task) => {
        const { note: _note, actions, target, ...rest } = task;
        if (mode === 'busy') return { ...task, note };
        if (mode === 'keep') return { ...rest, contentLine: note, ...(actions ? { actions } : {}), ...(target ? { target } : {}) };
        return { ...rest, note };
      });
      if (changed) await draw(mod);
    } catch {
      // The answer stands; only its note on the activity is missing.
    }
  });
}

/** A button pressed on the activity (iOS 17+), as the module reports it. */
export interface LiveActivityActionEvent extends Record<string, unknown> {
  token: string;
}

/**
 * Listens for the activity's buttons: iOS runs them in the app (woken in the background when it is not running), and the
 * module hands each one here; `finish` tells iOS the button's work is done.
 */
export function listenForLiveActivityActions(handle: (event: Record<string, unknown>) => Promise<void>): () => void {
  const mod = nativeModule();
  if (!mod || typeof mod.addListener !== 'function' || typeof mod.startActionDelivery !== 'function') return () => undefined;
  const subscription = mod.addListener('onLiveAction', (event) => {
    const token = typeof event['token'] === 'string' ? event['token'] : '';
    void handle(event)
      .catch(() => undefined)
      .finally(() => {
        try {
          if (token) mod.finishAction?.(token);
        } catch {
          // iOS ends the button's work itself after a while.
        }
      });
  });
  try {
    mod.startActionDelivery();
  } catch {
    // An older build without the buttons.
  }
  return () => subscription.remove();
}

/**
 * MC-287: the activity takes updates from the paired computers through the relay while the app is closed. The module reports
 * the activity's push token (ActivityKit's, '' once the activity ended); the app gives it to the relay with its push handle and
 * asks the hosts for `liveActivity` updates.
 */
export function listenForLiveActivityToken(handle: (token: string) => void): () => void {
  const mod = nativeModule();
  if (!mod || typeof mod.addListener !== 'function' || typeof mod.startTokenDelivery !== 'function') return () => undefined;
  const subscription = mod.addListener('onLiveToken', (event) => {
    const token = event['token'];
    handle(typeof token === 'string' && /^[0-9a-f]*$/i.test(token) ? token.toLowerCase() : '');
  });
  try {
    mod.startTokenDelivery();
  } catch {
    // An older build without remote updates.
  }
  return () => subscription.remove();
}

/** One pairing's key for the widget: the push key the host seals its board with, and the handle it seals for. */
export interface LiveActivityRemoteKey {
  storageId: string;
  handle: string;
  /** The 32-byte push key, base64. */
  key: string;
}

/** The words the widget writes a host's board with, in the app's language. */
export interface LiveActivityRemoteTexts {
  phases: Record<string, string>;
  progress: string;
  /** With `{count}`. */
  tasks: string;
  attention: string;
  more: string;
  rowsMore: string;
  /** The board's header (MC-569). */
  boardWaiting: string;
  boardRunning: string;
  boardDone: string;
  boardFailed: string;
  /** The answer buttons for each kind of permission (`claude`, `antigravity`, `antigravityOnce`). */
  buttons: Record<string, Array<{ id: string; title: string }>>;
}

const PHASES = ['starting', 'analyzing', 'working', 'verifying', 'waiting', 'finishing', 'completed', 'failed', 'stopped'];

/** The widget's words for a remote board, from the app's locale files. */
export function liveActivityRemoteTexts(
  actionsFor: (buttons: string) => Array<{ id: string; title: string }>,
): LiveActivityRemoteTexts {
  const count = { count: '{count}' };
  return {
    phases: Object.fromEntries(PHASES.map((phase) => [phase, t(`phone.push.phase.${phase}`)])),
    progress: t('phone.push.body.progress'),
    tasks: t('phone.push.group.tasks', count),
    attention: t('phone.push.group.attention', count),
    more: t('phone.push.group.more', count),
    rowsMore: t('phone.push.progress.more', count),
    boardWaiting: t('phone.push.board.waiting', count),
    boardRunning: t('phone.push.board.running', count),
    boardDone: t('phone.push.board.done', count),
    boardFailed: t('phone.push.board.failed', count),
    buttons: Object.fromEntries(['claude', 'antigravity', 'antigravityOnce'].map((kind) => [kind, actionsFor(kind)])),
  };
}

/**
 * Hands the widget the pairings' keys and its words, kept where the widget can read them (a keychain group the two share).
 * False when the module cannot keep them (an older build, or a build without the shared keychain group).
 */
export function setLiveActivityRemote(
  keys: LiveActivityRemoteKey[],
  texts: LiveActivityRemoteTexts,
  layout: LiveCardLayout = 'cards',
): boolean {
  const mod = nativeModule();
  if (!mod || typeof mod.setRemoteConfig !== 'function') return false;
  try {
    return mod.setRemoteConfig(JSON.stringify({ keys, texts, board: layout === 'board' })) === true;
  } catch {
    return false;
  }
}
