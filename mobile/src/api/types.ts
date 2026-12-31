/** Wire types for the MightyCode mobile protocol ("m1", protocol version 1). */

export const PROTOCOL_VERSION = 1;
/** Server-side limit for submitted text. */
export const MAX_TEXT_BYTES = 32 * 1024;
/** Server-side limit for the long-poll `wait` query parameter, in seconds. */
export const MAX_WAIT_SECONDS = 10;

/** Longest session title the host accepts, after trimming. */
export const MAX_TITLE_LENGTH = 80;
/** Largest `limit` the entries route accepts. */
export const MAX_ENTRY_PAGE = 100;
/** Page size the app asks for when walking back through history. */
export const ENTRY_PAGE_SIZE = 50;
/** Most `statusLine` lines the host may send. */
export const MAX_STATUS_LINES = 6;

/** Longest `output` the contract lets a Mighty block carry. */
export const MAX_BLOCK_OUTPUT = 2000;
/** Longest `result` the newest settled Mighty run carries. */
export const MAX_RUN_RESULT = 20_000;
/** Most `resultFiles` a Mighty run carries (the host's own cap). */
export const MAX_RUN_RESULT_FILES = 50;
/** Longest `summary`, and longest `activity` line, a Mighty block carries. */
export const MAX_BLOCK_SUMMARY = 1000;
/** Most `activity` lines a Mighty block carries. */
export const MAX_BLOCK_ACTIVITY = 8;

/** Attachment limits, the same numbers the Mac enforces. */
export const MAX_ATTACHMENTS = 8;
export const MAX_ATTACHMENT_BYTES = 5 * 1024 * 1024;
export const MAX_ATTACHMENTS_TOTAL_BYTES = 8 * 1024 * 1024;
/** `chunkSize` the host announces today; used when an answer leaves it out. */
export const DEFAULT_CHUNK_SIZE = 196_608;
/** Body limit of the chunk route alone. */
export const MAX_CHUNK_BODY_BYTES = 300 * 1024;
/**
 * Largest chunk whose base64 still fits `MAX_CHUNK_BODY_BYTES`: base64 grows three
 * bytes into four, so `4 * ceil(n / 3) <= 307200` gives `n <= 230400`.
 */
export const MAX_CHUNK_BYTES = 230_400;

/** The pane kinds the phone may create. */
export type SessionKind = 'claude' | 'shell';
/**
 * The IO pane an agent pane owns: its dedicated terminal pane. The phone lists it
 * beside the agent pane and cannot command it (it arrives with `terminal: true`).
 */
export type AgentIOPaneKind = 'agent-terminal';
/**
 * Every pane kind a current host puts in the pane list. An older desktop may still send
 * the kinds of its in-app browser (`browser`, `agent-browser`): the phone lists such a
 * pane as a plain one under the kind's own word, as any kind it does not know.
 */
export type PaneKind = SessionKind | AgentIOPaneKind;

/** True for a pane an agent pane owns rather than one the user opened. */
export function isAgentIOPane(kind: string): kind is AgentIOPaneKind {
  return kind === 'agent-terminal';
}
export type Provider = 'claude' | 'codex' | 'gemini' | 'pi' | 'opencode' | 'hermes';
export type SessionStatus = 'idle' | 'running' | 'completed' | 'error' | 'stopped';
export type LogEntryKind = 'user' | 'assistant' | 'system' | 'output' | 'error';
export type SubmitAccepted = 'started' | 'steered' | 'queued';
export type SubmitMode = 'steer' | 'queue';
export type AgentViewMode = 'plain' | 'mighty';
/**
 * The fixed `mightyStyle` vocabulary (contract 7.2). A pane running any other style
 * carries `cli` here and the truth in `styleId`, so an older phone sees a plain CLI pane.
 */
export type MightyStyle = 'cli' | 'ouroboros';
export type CommandSource = 'app' | 'builtin' | 'project' | 'user' | 'plugin';
export type MightyBlockKind = 'main' | 'agent' | 'task' | 'steer' | 'compact' | 'question';
export type MightyBlockStatus = 'running' | 'waiting' | 'completed' | 'error' | 'stopped';
export type CommandAction = 'model' | 'permission' | 'clear' | 'usage' | 'help' | 'rename';
/** The command actions the host runs through `POST /command`. */
export type MessageCommandAction = 'clear' | 'usage' | 'help';

/** Optional host features; a feature is shown only when `/m1/info` advertises it. */
export type Capability =
  | 'submit-mode'
  | 'queue'
  | 'pane'
  | 'history'
  | 'settings'
  | 'commands'
  | 'mighty'
  | 'status'
  | 'attachments'
  | 'style'
  | 'files'
  | 'screenShare'
  | 'push'
  | 'fileChanges'
  | 'workMap'
  | 'appUpdate'
  /** The host runs pi as a fourth agent (provider `pi`); a phone offers it for a new pane only then. */
  | 'pi'
  /** The host runs opencode (provider `opencode`); a phone offers it for a new pane only then. */
  | 'opencode'
  /** The host runs Hermes Agent (provider `hermes`); a phone offers it for a new pane only then. */
  | 'hermes'
  /**
   * The host sends the role view (docs/mobile-remote.md "역할 보기") to a phone that asks with `roles=1`: who each block is, a
   * Claude pane's background work fanned out under its request as compact rows, the delegate lines, the way back, the advisor
   * and the session log's status line. A phone asks only a host that lists it (an older host answers 400 to the name).
   */
  | 'roles'
  /** The host exposes saved prompts (`GET /m1/sessions/{id}/prompts`, `POST /m1/sessions/{id}/prompt-send`). */
  | 'savedPrompts'
  /** The host reads a worktree pane's pre-merge checks for the phone (`GET /m1/sessions/{id}/checks`, MC-27). */
  | 'mergeChecks'
  /** The host shows and acts on a pane's compare runs (`GET`/`POST /m1/sessions/{id}/compare/{compareId}`, MC-29). */
  | 'compare'
  /** The host edits and moves a pane's queued rows (`POST /m1/sessions/{id}/queue/{itemId}/edit|move`, MC-49). */
  | 'queueEdit'
  /**
   * The host sends a session detail's entries as only what changed since the window the phone names with `bodySince` (MC-53,
   * `lib/body-delta.ts`). An older host does not know the name and would refuse it, so it is sent only to a host that lists it.
   */
  | 'bodyDelta'
  /**
   * The host starts and stops a worktree's approved `.mighty.yaml` run actions (`POST /m1/sessions/{id}/run-actions`) and names
   * them on the bar (`runActions`, a running one's `privateUrl`), MC-44.
   */
  | 'runActions'
  /**
   * MC-107: the host shows its bots, their reports and the approvals waiting (`GET /m1/bots`, `/m1/state`'s `botsRevision`) and
   * takes their actions (`POST /m1/bots/{handle}/run|sleep|wake`, `/m1/bot-reports/{id}/read|rerun`, `/m1/bot-approvals/{id}/approve|skip`).
   */
  | 'bots'
  /**
   * MC-158: the host shows its loops, live progress and per-turn records (`GET /m1/loops`, `GET /m1/loops/{id}/rounds`,
   * `/m1/state`'s `loopsRevision`) and takes pause/resume/stop actions (`POST /m1/loops/{id}/pause|resume|stop`).
   */
  | 'loops'
  /**
   * Interactive loop control from the phone: non-interrupting status notes (`POST /m1/loops/{id}/note`),
   * closing/discarding finished loops (`POST /m1/loops/{id}/forget`), drafting criteria (`POST /m1/loops/draft`),
   * and starting new workspace loops (`POST /m1/loops/start`).
   */
  | 'loopControl'
  /** GitHub #101: the desktop's disk cleanup window (`GET`/`POST /m1/disk-cleanup`). */
  | 'diskCleanup'
  /** MC-418: read-only daily token counts and explicitly shared account limits. */
  | 'glance'
  /** MC-444: `submit` takes a `sendId`; the same send sent again answers with the first one and runs nothing again. */
  | 'sendOnce'
  /** MC-441: `POST /m1/bot-reports/{id}/rerun-preview` says what a 다시 실행 would start before it does. */
  | 'rerunPreview'
  /**
   * MC-393: a paired phone lets a new browser use the computer, or refuses it (`GET /m1/web-approvals`, `POST …/{id}/allow|deny`,
   * `/m1/state`'s `webApprovalsRevision`).
   */
  | 'webApproval'
  /**
   * MC-573: a loop started from the phone may look for better ways (`propose` of `POST /m1/loops/start`), and the person answers the
   * ones it proposes (`POST /m1/loops/{id}/proposal`).
   */
  | 'loopProposals'
  /**
   * MC-578: the person answers what a finished loop taught (`POST /m1/loops/{id}/point`), a draft names the saved points the loop would
   * be given (`usedPoints`), and `POST /m1/loops/start` takes `usePoints: false` and the judge's `rubric`.
   */
  | 'loopImprove';

export const CAPABILITIES: readonly Capability[] = [
  'submit-mode',
  'queue',
  'pane',
  'history',
  'settings',
  'commands',
  'mighty',
  'status',
  'attachments',
  'style',
  'files',
  'screenShare',
  'push',
  'fileChanges',
  'workMap',
  'appUpdate',
  'pi',
  'opencode',
  'hermes',
  'roles',
  'savedPrompts',
  'mergeChecks',
  'compare',
  'queueEdit',
  'bodyDelta',
  'runActions',
  'bots',
  'loops',
  'loopControl',
  'diskCleanup',
  'glance',
  'sendOnce',
  'rerunPreview',
  'webApproval',
  'loopProposals',
  'loopImprove',
] as const;

export interface HostInfo {
  protocol: number;
  hostId: string;
  hostName: string;
  appVersion: string;
  platform: string;
  /** Absent on hosts older than the capability extension. */
  capabilities?: string[];
}

export interface MobileWorkspace {
  id: string;
  name: string;
  path: string;
}

export interface MobileSessionPreview {
  kind: string;
  text: string;
}

export interface MobileSessionSummary {
  id: string;
  workspaceId: string;
  title: string;
  kind: PaneKind;
  provider: Provider;
  model: string;
  status: SessionStatus;
  revision: number;
  updatedAt: string;
  preview?: MobileSessionPreview;
  pendingPermissions: number;
  pendingQuestions: number;
  /** Background work left after the agent’s turn. The pane still runs. Omitted on older hosts and while waiting for a person. */
  waiting?: { agents: number; commands: number; others: number; total: number };
  queued: number;
  resumeId?: string;
  /** Local terminal pane: cannot receive commands from mobile. */
  terminal: boolean;
  agentViewMode?: AgentViewMode;
  mightyStyle?: MightyStyle;
  /**
   * The style actually driving the pane ("style"). Open string: the host owns the set,
   * and `styleId` wins over `mightyStyle` whenever both arrive (contract 7.2).
   */
  styleId?: string;
  /**
   * "auto" — title follows the latest request; "fixed" — user renamed it.
   * Absent on older hosts; treat absence as "auto".
   */
  titleMode?: 'auto' | 'fixed';
  /**
   * The full id `model` stands for today (`opus` → `claude-opus-5-5`), only for its label
   * (`modelLabel`). Absent on older hosts and whenever the host does not know it.
   */
  resolvedModel?: string;
  /**
   * Whether text sent while the pane runs could join the running turn (steer). Always false
   * from host 0.4.35; the phone doesn't read it and always sends `mode: 'queue'` to a busy pane.
   */
  canSteer?: boolean;
  /**
   * A Mighty Orchestration child pane's parent pane (Mac and Windows). The list draws the child one
   * step in under its parent when the parent is listed too. Absent on other panes and older hosts.
   */
  parentSessionId?: string;
  /** That child's state as the host's sidebar says it (`ChildState`): an open string. */
  childState?: string;
  /**
   * The pane works in its own git worktree: its branch, the branch it merges into, its PORT and where it stands. Sent by
   * the Swift Mac host (0.4.61+) and the Rust host (Mac and Windows, 0.6.0+), which take `POST …/worktree` for it.
   * Absent on every other pane and from older hosts.
   */
  worktree?: MobilePaneWorktree;
  /** MC-26: why the desktop marks the pane as waiting for you (a terminal's notification or bell, a card, a failed setup). */
  attention?: MobilePaneAttention;
  /** MC-28: the pane this one was forked from (its id, the request it forked at, its title then). */
  forkedFrom?: MobileForkedFrom;
  /** MC-225: the pane whose usage limit caused this continuation pane to be created. */
  continuedFrom?: MobileContinuationLink;
  /** MC-225: continuation panes created from this pane after a usage limit. */
  continuedTo?: MobileContinuationLink[];
  /** MC-29: the compare runs this pane started, newest last. */
  compareRuns?: MobileCompareRun[];
  /** MC-29: the compare run this pane is a child of. */
  compareId?: string;
  /** MC-34: the pane's agent runs in the desktop's OS sandbox. */
  sandboxed?: boolean;
  /** MC-428: the pane runs in a folder other than its workspace root (no worktree bar), so its result links are its own. */
  ownFolder?: boolean;
}

/** MC-26: the desktop's mark on a pane waiting for you. `kind` is an open string (`notify`, `bell`, `approval`, `question`, `setupFailed`). */
export interface MobilePaneAttention {
  kind: string;
  text: string;
  /** RFC 3339. */
  at: string;
}

/** MC-28: where a forked pane came from. */
export interface MobileForkedFrom {
  paneId: string;
  requestId?: string;
  title?: string;
}

export interface MobileContinuationLink {
  paneId: string;
  title?: string;
  provider?: string;
}

/** MC-29: one compare run as the pane summary carries it. */
export interface MobileCompareRun {
  id: string;
  /** The request, at most 400 characters. */
  request: string;
  baseCommit: string;
  test?: string;
  createdAt?: string;
  children: MobileCompareChild[];
}

export interface MobileCompareChild {
  id: string;
  provider: string;
  model?: string;
  /** Why it could not start. */
  failure?: string;
  costUsd?: number;
  /** `running`, `passed` or `failed`. */
  testState?: string;
}

/** A pane's own worktree as the Mac's bar shows it (no path). Counts are absent until the Mac has read them. */
export interface MobilePaneWorktree {
  /** `mighty/<pane id>`. */
  branch: string;
  /** The branch a merge goes into. */
  base: string;
  port: number;
  /** Commits the base lacks. */
  ahead?: number;
  /** Commits the base moved ahead since the worktree was made. */
  behind?: number;
  /** Files changed and not committed, new ones too. */
  changed?: number;
  /** The workspace's setup command: `running`, `done` or `failed` (an open string). */
  setup?: string;
  /** The last merge can still be undone (the Mac checks again). */
  canUndo?: boolean;
  /** The last merge was refused for a conflict. */
  conflict?: boolean;
  /** A merge, undo or discard of the pane is under way on the Mac. */
  busy?: boolean;
  /** Open children on the pane's branch: the Mac refuses a discard while there are any. */
  children?: number;
  /** MC-25: the worktree's port block (`MIGHTY_PORT`, `MIGHTY_PORT_COUNT`), both or neither. */
  portBase?: number;
  portCount?: number;
  /** MC-25: the run actions running in the worktree, with the address each printed (the desktop's localhost). */
  actions?: MobileRunAction[];
  /** MC-44 ("runActions"): the approved `.mighty.yaml`'s run actions the phone may start here. */
  runActions?: string[];
}

export interface MobileRunAction {
  name: string;
  url?: string;
  /**
   * MC-44 ("runActions"): the same server at the computer's Tailscale address, sent only while it answers there; the phone opens
   * it (it reaches it when it is on the same tailnet).
   */
  privateUrl?: string;
}

/** MC-44: what `POST /m1/sessions/{id}/run-actions` does with one of the worktree's run actions. */
export type RunActionVerb = 'start' | 'stop';

/** MC-44: a run action's answer: `done` and the line the desktop also wrote in the pane. */
export interface RunActionResult {
  protocol: number;
  done: boolean;
  message?: string;
}

/** What `POST /m1/sessions/{id}/worktree` does. The phone confirms `discard` itself. */
export type PaneWorktreeAction = 'refresh' | 'merge' | 'commitMerge' | 'undo' | 'resolveConflict' | 'discard';

/** A worktree action's answer: `done` false is a refusal the Mac also wrote in the pane, `message` its words. */
export interface PaneWorktreeResult {
  protocol: number;
  done: boolean;
  message?: string;
  /**
   * MC-27 (Rust host): the merge was not made because the pre-merge checks still warn; asked once more, the phone sends the same
   * action with `confirmed: true`. `message` holds the warnings in the desktop's words for a phone that does not know this.
   */
  confirm?: { warnings: MergeWarning[] };
}

/** MC-27: one reason to look again before merging (`git.checks.warn.<code>`), and how many. */
export interface MergeWarning {
  code: string;
  count: number;
}

/** MC-27: one part of the pre-merge checks, or why it could not be read. */
export type ChecksPart<T> = { ok: true; value: T } | { ok: false; reason: string; cli?: string; detail?: string };

export interface ChecksGit {
  head: string;
  base?: string | null;
  uncommitted: number;
  conflicted: number;
  ahead: number;
  behind: number;
}

export interface ChecksPr {
  hosting: string;
  number: number;
  url: string;
  /** `open`, `merged` or `closed`. */
  state: string;
  title: string;
  isDraft: boolean;
  /** `mergeable`, `conflicting` or `unknown`. */
  mergeable: string;
  /** `approved`, `changesRequested`, `reviewRequired` or empty. */
  reviewDecision: string;
}

export interface ChecksCiItem {
  name: string;
  /** `passed`, `failed`, `pending` or `skipped`. */
  state: string;
  url: string;
}

export interface ChecksThread {
  id: string;
  path: string;
  line: number | null;
  outdated: boolean;
  author: string;
  /** The first comment's start, redacted by the host. */
  body: string;
  url: string;
  replies: number;
}

export interface ChecksChecklist {
  total: number;
  remaining: string[];
}

/** `GET /m1/sessions/{id}/checks` ("mergeChecks"): the desktop's 점검 tab for the pane's worktree, read now. */
export interface MergeChecks {
  protocol: number;
  git: ChecksPart<ChecksGit>;
  pr: ChecksPart<ChecksPr>;
  checks: ChecksPart<ChecksCiItem[]>;
  threads: ChecksPart<ChecksThread[]>;
  checklist: ChecksPart<ChecksChecklist>;
  warnings: MergeWarning[];
}

/** MC-29: a compare child's phase as the desktop's compare view words it (an open string). */
export type ComparePhase = 'starting' | 'running' | 'reported' | 'ended' | 'failed' | 'merged' | 'discarded';

/** One column of the compare view (`GET /m1/sessions/{id}/compare/{compareId}`, "compare"). */
export interface CompareColumn {
  id: string;
  agent: string;
  agentLabel?: string;
  model?: string | null;
  phase: ComparePhase | string;
  failure?: string | null;
  files?: number | null;
  added?: number | null;
  removed?: number | null;
  elapsed?: number | null;
  running?: boolean;
  costUsd?: number | null;
  portBase?: number | null;
  portCount?: number | null;
  test?: { state: string; exitCode?: number | null; output?: string | null } | null;
  canOpen?: boolean;
  canMerge?: boolean;
  canDiscard?: boolean;
}

export interface CompareView {
  protocol: number;
  /** The group is no longer on its pane. */
  gone?: boolean;
  id?: string;
  request?: string;
  baseShort?: string;
  baseBranch?: string | null;
  test?: string | null;
  testName?: string | null;
  createdAt?: string | null;
  children?: CompareColumn[];
}

/** Body of `POST /m1/sessions/{id}/compare/{compareId}`. */
export interface CompareActionRequest {
  action: 'merge' | 'discard' | 'discardRest';
  childId?: string;
  ids?: string[];
  confirmed?: boolean;
}

/** A compare action's answer: like a worktree action's, and after a merge the other children still open (`rest`). */
export interface CompareActionResult {
  protocol: number;
  done: boolean;
  message?: string;
  confirm?: { warnings: MergeWarning[] };
  rest?: { id: string; label: string }[];
}

/** MC-418: GET /m1/glance. Timestamps are UNIX ms. A limit group is scoped to the source computer. */
export interface GlanceUsage {
  version: 1;
  day: string;
  timeZone: string;
  measuredAt: number;
  todayUntil: number;
  /** MC-431: `costUsd` is the model's cost today as its agent reported it (missing from an older host). */
  models: { provider: string; model: string; tokens: number; costUsd?: number }[];
  quotaState: 'shared' | 'private' | 'unavailable';
  quotas: {
    provider: string;
    group: string;
    period: string;
    usedPercent: number;
    measuredAt: number;
    resetsAt?: number;
  }[];
  /** MC-431: the last seven days' cost in USD, the oldest first and today last (missing from an older host). */
  weekCostUsd?: number[];
  /** MC-570: `[pane id, step in progress (1-based), steps]` of the panes with a plan (missing from an older host). */
  steps?: [string, number, number][];
}

export interface MobileState {
  protocol: number;
  revision: number;
  hostName: string;
  workspaces: MobileWorkspace[];
  sessions: MobileSessionSummary[];
  /** Where the desktop app's update stands; absent on a build that cannot update itself (docs/phone-desktop-update.md). */
  appUpdate?: MobileAppUpdate;
  /** MC-107: moves whenever the host's bots, their reports or the approvals waiting change; absent on a host without bots. */
  botsRevision?: number;
  /** MC-158: moves whenever the host's loops change; absent on a host without loops. */
  loopsRevision?: number;
  /** MC-418: advances on a change to the visible workspaces or to quota sharing. */
  glanceRevision?: number;
  /** MC-393: moves when a browser starts or stops waiting to be allowed; absent on a host whose web is off. */
  webApprovalsRevision?: number;
  /**
   * MC-582: the questions of bots and loops (and other alerts no pane's request is) that wait for an answer now, by the key in
   * their push's id (`host:wait:<key>`), and the host's time (epoch ms) just before it read them. Absent on an older host: not known.
   */
  waits?: { at: number; keys: string[] };
}

/** MC-107: where a bot stands, as the desktop's 봇 tab says it. */
export type BotState = 'needsYou' | 'working' | 'idle' | 'asleep';
/** A bot report's status: nothing to do, a report, needs the person, failed. */
export type BotReportStatus = 'ok' | 'report' | 'needs' | 'failed';

/** A bot's last report, as its row shows it. */
export interface MobileBotLastReport {
  id: string;
  status: BotReportStatus;
  summary: string;
  at: string;
  unread: boolean;
}

/** One bot of `GET /m1/bots` (MC-107). */
export interface MobileBot {
  /** Its pane's id (창 열기 opens it). */
  id: string;
  handle: string;
  kind: 'independent' | 'workspace';
  workspace?: string;
  workspaceId?: string;
  state: BotState;
  /** The desktop line's own words while it waits or works. */
  detail?: string;
  /** Its pane's title. */
  title?: string;
  asleep: boolean;
  jobs: number;
  jobNames: string[];
  /** RFC 3339. */
  nextRun?: string;
  /** MC-183: the schedule that next run is. */
  nextJob?: string;
  /** MC-183: its notices are turned off. */
  muted?: boolean;
  /** MC-183: its last runs and its figures over 7 and 30 days. */
  home?: MobileBotHome;
  report?: MobileBotLastReport;
}

/** MC-183: a bot's runs over the last `days` days. */
export interface MobileBotMetrics {
  days: number;
  runs: number;
  successPercent?: number;
  quiet: number;
  interventions: number;
  averageCost?: number;
}

/** MC-183: one run of a bot's home. */
/** MC-442: where a bot's run stands, by the desktop bot home's rule. */
export type BotRunPhase = 'accepted' | 'waitingTurn' | 'running' | 'needsYou' | 'done' | 'startFailed' | 'failed' | 'stopped' | 'skipped';

export interface MobileBotRun {
  name: string;
  state: string;
  word: string;
  /** MC-442: the desktop bot home's phase of the run (`botHome.phase.*`); absent from an older host. */
  phase?: BotRunPhase;
  at: string;
  times: number;
  why?: string;
  /** MC-492: a start the daily budget held (the phone offers its usage); absent from an older host. */
  budget?: boolean;
}

export interface MobileBotHome {
  upcoming?: { key: string; name: string; enabled: boolean; own: boolean; kind: string; next?: string }[];
  recent: MobileBotRun[];
  metrics: MobileBotMetrics[];
  /** MC-492: its one-time requests (the desktop bot home's 기다리는 부탁), newest first; absent from an older host. */
  once?: MobileOnceRequest[];
  /** MC-492: the one-time request its chat waits to have confirmed (the desktop's card); absent when there is none. */
  onceDraft?: MobileOnceDraft;
}

/** MC-492: how a one-time request stands (bot_once.rs `OnceStatus`). */
export type OnceStatus = 'watching' | 'met' | 'cancelled' | 'expired' | 'unreachable' | 'paused';

/** MC-492: one question a draft still asks (bot_once.rs `draft_card`'s `gaps`); the phone answers only `confirmUntil`. */
export interface MobileOnceGap {
  kind: 'url' | 'condition' | 'until' | 'confirmUntil';
  ask: string;
  proposed?: string;
}

/** MC-492: the one-time request a bot proposed in its chat, as the desktop's card says it; nothing is watched until 이대로 시작. */
export interface MobileOnceDraft {
  id: string;
  summary: string;
  facts: string[];
  gaps: MobileOnceGap[];
  warnings: string[];
  /** The address cannot be checked at all (a sign-in, no list of posts): it does not start. */
  blocked: boolean;
  /** The address is being opened once to see whether it can be checked. */
  looking: boolean;
}

/** MC-492: one of a bot's one-time requests (bot_once.rs `waiting_card`). */
export interface MobileOnceRequest {
  key: string;
  status: OnceStatus;
  place: string;
  what: string;
  untilWords: string;
  lastCheck?: string;
  nextCheck?: string;
  why?: string;
  question?: string;
  /** The chat it was asked in, while it is there. */
  pane?: string;
  /** What it found, and where that went. */
  result?: { title: string; url?: string; to: 'chat' | 'reports' };
}

/** One line of a report: its words and, at most, an http(s) link. */
export interface MobileBotReportItem {
  text: string;
  url?: string;
  /** MC-443: a file or place only the computer opens (its path stays there): the phone says where instead of opening anything. */
  onComputer?: boolean;
}

/** One bot report, the newest first (MC-107). */
export interface MobileBotReport {
  id: string;
  handle: string;
  pane?: string;
  status: BotReportStatus;
  summary: string;
  items: MobileBotReportItem[];
  at: string;
  job?: string;
  reason?: string;
  eventUrl?: string;
  costUsd?: number;
  seconds?: number;
  read: boolean;
  unread: boolean;
  repeat: number;
  /** The run it came from can be fired again (다시 실행). */
  rerun?: boolean;
}

/** A trigger's action waiting for the person's 실행 / 건너뛰기 (MC-99, MC-107). */
export interface MobileBotApproval {
  id: string;
  rule: string;
  workspace?: string;
  type: string;
  subject: string;
  title?: string;
  url?: string;
  what: string;
  preview?: string;
  at: string;
}

/** `GET /m1/bots`. */
export interface MobileBots {
  briefing?: { at: number; rows: Pick<MobileBotReport, 'id' | 'handle' | 'summary'>[] };
  protocol: number;
  bots: MobileBot[];
  reports: MobileBotReport[];
  approvals: MobileBotApproval[];
  unread: number;
  /** MC-183: 모두 멈춤 is on (nothing starts on its own). */
  paused: boolean;
}

/** `POST` on a bot, a report or an approval: done, with the desktop's words when it has some. */
export interface MobileBotAnswer {
  ok: boolean;
  note?: string;
  /** MC-441: `rerun-preview`'s answer: what the 다시 실행 would start (read with `parseRerunPreview`). */
  preview?: unknown;
}

/** MC-441: what a report's 다시 실행 would start, as the desktop says before it does (the report box shows the same). */
export interface MobileRerunPreview {
  name: string;
  workspace?: string;
  folder?: string;
  what: string;
  subject?: string;
  /** Nothing changed since that run. */
  same: boolean;
  changes: string[];
  /** What stops it now: it must not run until fixed. */
  blocked: string[];
  /** MC-441: the version of the job the preview showed; the yes sends it back, so a job changed meanwhile is refused. */
  version?: string;
  /** Why there is nothing to run again. */
  error?: string;
}

export type BotVerb = 'enable' | 'disable' | 'run' | 'sleep' | 'wake' | 'mute' | 'unmute';
/** MC-492: a one-time request's card: 이대로 시작 or 취소 on the draft (`id`), 이 부탁만 취소 on a request (`key`). */
export type BotOnceAct =
  | { verb: 'once-start'; id: string; confirmUntil?: boolean }
  | { verb: 'once-dismiss'; id: string }
  | { verb: 'once-cancel'; key: string };
export type BotReportVerb = 'read' | 'rerun' | 'rerun-preview';
export type BotApprovalVerb = 'approve' | 'skip';

// ── MC-393: a new browser waiting to be allowed ─────────────────────────────

export interface MobileWebApproval {
  /** Names this one ask, and nothing about the browser. */
  id: string;
  /** What the browser calls itself: another can use the same name. */
  name: string;
  secondsLeft: number;
  access: { read: boolean; execute: boolean; respond: boolean; settings: boolean };
  workspaces: { name: string; path: string }[];
  /** The shared bots' handles. */
  bots: string[];
}

export interface MobileWebApprovals {
  protocol: number;
  computer: string;
  approvals: MobileWebApproval[];
}
export type WebApprovalVerb = 'allow' | 'deny';

// ── MC-158: loops ───────────────────────────────────────────────────────────

export type LoopState = 'draft' | 'running' | 'paused' | 'passed' | 'failed' | 'stopped';
export type LoopPhase = 'prepare' | 'build' | 'verify' | 'repair' | 'judge' | 'improve' | 'done';
export type CriterionStatus = 'pending' | 'passed' | 'failed';
export type IterationOutcome = 'running' | 'passed' | 'failed' | 'stopped';
export type ImprovementOutcome = 'running' | 'kept' | 'reverted' | 'nothing' | 'unfinished';
export type LoopVerdict = 'met' | 'notMet' | 'unavailable';
export type LoopVerb = 'pause' | 'resume' | 'stop';

export interface MobileLoopCriterionCheck {
  kind: string;
  name?: string | null;
  command?: string | null;
  cwd?: string | null;
}

export interface MobileLoopEvidence {
  level: string;
  summary: string;
  at: string;
  durationMs?: number;
}

export interface MobileLoopCriterion {
  id: string;
  text: string;
  check: MobileLoopCriterionCheck;
  level: string;
  status: CriterionStatus;
  evidence?: MobileLoopEvidence | null;
}

export interface MobileLoopLimits {
  maxIterations: number;
  maxMinutes: number;
  maxCostUsd: number;
}

export interface MobileLoopIteration {
  n: number;
  kind: string;
  runId?: string | null;
  startedAt: string;
  finishedAt?: string | null;
  outcome: IterationOutcome;
  failed: string[];
  flaky?: string[];
  changedFiles: number;
  added: number;
  removed: number;
  costUsd: number;
}

export interface MobileLoopImprovement {
  round: number;
  lens: string;
  runId?: string | null;
  /** MC-573: the accepted proposal this one carries out. */
  proposal?: string;
  startedAt: string;
  finishedAt?: string | null;
  outcome: ImprovementOutcome;
  changedFiles: number;
  added: number;
  removed: number;
  costUsd: number;
  failed?: string[];
  flags?: string[];
}

export interface MobileLoopJudgement {
  at: string;
  verdict: LoopVerdict;
  reason: string;
  agent?: string | null;
  model?: string | null;
  sameAgent?: boolean;
  costUsd: number;
}

/** MC-573: a similar feature a proposal learned from. */
export interface MobileLoopProposalSource {
  name: string;
  url?: string;
  lesson: string;
}

/** MC-573: a better way another agent sees for the goal, for the person to take or leave. */
export interface MobileLoopProposal {
  id: string;
  /** `direction`: before the work; `improve`: in a round of improvement. */
  stage: string;
  round: number;
  at: string;
  title: string;
  why: string;
  change: string;
  others: string[];
  sources: MobileLoopProposalSource[];
  /** `waiting`, `accepted` or `declined`. */
  status: string;
  /** Accepted by the loop itself, as the person said it may. */
  auto?: boolean;
  decidedAt?: string;
}

/** MC-573: one look for proposals and what came of it (`found`, `nothing` or `unavailable`). */
export interface MobileLoopProposalAsk {
  stage: string;
  round: number;
  at: string;
  outcome: string;
  reason?: string;
  agent?: string;
}

export interface MobileLoopProposals {
  /** The loop takes every later proposal without asking. */
  autoAccept: boolean;
  items: MobileLoopProposal[];
  asks: MobileLoopProposalAsk[];
}

/** MC-573: the person's word: on one proposal, or that this loop takes the later ones by itself. */
export interface MobileLoopProposalAnswer {
  proposalId?: string;
  accept?: boolean;
  auto?: boolean;
}

/** MC-526: one thing the loop had to get past, which its point rests on. */
export interface MobileLoopPointFact {
  /** `criterion`, `judge` or `improvement`. */
  kind: string;
  n: number;
  criterion?: string;
  text: string;
  times: number;
}

/** MC-526: a saved point a loop was given, or would be. */
export interface MobileLoopUsedPoint {
  id: string;
  text: string;
}

/** MC-526: the one thing a finished loop taught, for the project's next loops. */
export interface MobileNextLoopPoint {
  at: string;
  state: 'proposed' | 'saved';
  situation: string;
  action: string;
  evidence: MobileLoopPointFact[];
  agent?: string;
}

/** MC-578: the person's word on that point: saved as it reads here, or dropped. */
export type MobileLoopPointAnswer = { save: true; situation: string; action: string } | { save: false };

export interface MobileLoopGuard {
  protectedFiles: number;
  touched: string[];
  testsAtStart: number;
  testsNow: number;
  skipsAdded: number;
  flags: string[];
  unavailable?: boolean;
  unavailableReason?: string | null;
}

export interface MobileLoopCheckProgress {
  id: string;
  state: string;
  startedAt?: string;
  durationMs?: number;
  summary?: string;
  line?: string;
}

export interface MobileLoopProgress {
  step: string;
  since: string;
  agent?: string;
  checks?: MobileLoopCheckProgress[];
}

export interface MobileLoopLimitRun {
  kind: string;
  n: number;
  lens?: string | null;
  runId?: string | null;
  startedAt: string;
  finishedAt?: string | null;
  changedFiles: number;
  added: number;
  removed: number;
  costUsd: number;
  inTurn?: boolean;
}

export interface MobileLoopAgentNote {
  id: string;
  at: string;
  from: string;
  fromPaneId?: string | null;
  text: string;
  delivered?: boolean;
}

/** MC-274: one criterion a stop is about. */
export interface MobileLoopStopCriterion {
  id: string;
  title: string;
  command?: string | null;
  cwd?: string | null;
  exitCode?: number | null;
  timedOut?: boolean;
  cause: string;
  said?: string;
}

/** MC-274: why a loop ended other than passed. */
export interface MobileLoopStopDetail {
  reason: string;
  phase: string;
  iteration?: number | null;
  criteria?: MobileLoopStopCriterion[];
  command?: string | null;
  message?: string | null;
  /** MC-527: sameFailure: the earlier turn whose failure came back after others in between. */
  returnedRound?: number | null;
}

export interface MobileLoop {
  id: string;
  paneId: string;
  workspaceId: string;
  workspace?: string;
  branch?: string;
  baseBranch?: string;
  paneOpen?: boolean;
  /** MC-293: the connected computer this loop runs on; such a loop is shown as last seen, without controls. */
  computer?: string;
  readOnly?: boolean;
  title: string;
  goal: string;
  state: LoopState;
  phase: LoopPhase | string;
  criteria: MobileLoopCriterion[];
  limits: MobileLoopLimits;
  iterations: MobileLoopIteration[];
  improvements?: MobileLoopImprovement[];
  limitRuns?: MobileLoopLimitRun[];
  agentNotes?: MobileLoopAgentNote[];
  improveEnd?: string | null;
  improve?: { lenses: string[]; rounds: number } | null;
  judge?: string | null;
  judgements?: MobileLoopJudgement[];
  /** MC-573: absent on a loop that looks for no better ways. */
  proposals?: MobileLoopProposals;
  /** MC-526: absent while there is nothing to save, and once it was dropped. */
  nextLoopPoint?: MobileNextLoopPoint;
  usedPoints?: MobileLoopUsedPoint[];
  guard: MobileLoopGuard;
  costUsd: number;
  startedAt?: string | null;
  finishedAt?: string | null;
  stopReason?: string | null;
  /** MC-274: why it ended, in detail (the desktop keeps the output tails; the phone gets none). */
  stopDetail?: MobileLoopStopDetail | null;
  pauseReason?: string | null;
  usageLimitFallback?: string | null;
  limitResetsAt?: string | null;
  switchedFromProvider?: string | null;
  baseCommit?: string | null;
  pausing?: boolean;
  activeMinutes?: number;
  activeAt?: string | null;
  requireNewTest?: boolean;
  baseline?: { at: string; passed: string[]; failed: string[] } | null;
  bot?: string | null;
  mergedCommit?: string | null;
  mergedBaseBranch?: string | null;
  /** MC-248: the merge step (the bot resolves a conflict, the criteria run again, then it is merged), while it lasts or when it is stuck. */
  mergeStep?: MobileLoopMergeStep;
  /** MC-249: when the person completed the loop (루프 완료); it then stays in the 완료 group until deleted. */
  completedAt?: string;
  progress?: MobileLoopProgress;
}

export interface MobileLoopMergeStep {
  stage: 'resolving' | 'checking' | 'repairing' | 'merging' | 'stuck';
  attempt: number;
  startedAt: string;
  at?: string;
  note?: string;
  failed?: string[];
}

export interface MobileLoops {
  protocol: number;
  enabled: boolean;
  loops: MobileLoop[];
}

export interface MobileLoopDraft {
  id: string;
  workspaceId: string;
  goal: string;
  criteria: MobileLoopCriterion[];
  limits: MobileLoopLimits;
  /** MC-578: the saved points the loop would be given. */
  usedPoints?: MobileLoopUsedPoint[];
}

export interface MobileLoopStartPayload {
  workspaceId: string;
  agent: string;
  model?: string;
  goal: string;
  criteria: MobileLoopCriterion[];
  limits: MobileLoopLimits;
  improve?: { lenses: string[]; rounds: number } | null;
  judge?: string | null;
  /** MC-573: better ways are looked for: each asked about, or all taken. Sent only to a host with `loopProposals`. */
  propose?: 'ask' | 'auto';
  /** What "reached" means beyond the goal's words, for the judge. Sent only to a host with `loopImprove`. */
  rubric?: string;
  /** MC-578: the loop is given no saved points. Sent only to a host with `loopImprove`. */
  usePoints?: false;
}

export interface MobileLoopForgetAnswer {
  forgotten: boolean;
  id?: string;
}

export interface MobileLoopRoundStep {
  text: string;
  status: string;
  startedAt?: string;
  endedAt?: string;
  files: number;
}

export interface MobileLoopRoundSaid {
  at?: string;
  text: string;
}

export interface MobileLoopRoundHelper {
  title: string;
  status: string;
}

export interface MobileLoopRoundFile {
  path: string;
  oldPath?: string;
  status: string;
  added?: number;
  removed?: number;
}

export interface MobileLoopRoundCheck {
  id: string;
  passed?: boolean;
  summary: string;
  durationMs: number;
}

export interface MobileLoopRound {
  runId: string;
  asked: string;
  plan: MobileLoopRoundStep[];
  said: MobileLoopRoundSaid[];
  uses: Record<string, number>;
  helpers: MobileLoopRoundHelper[];
  answer: string;
  base?: string;
  tree?: string;
  files: MobileLoopRoundFile[];
  more: number;
  checks: MobileLoopRoundCheck[];
  live: boolean;
}

export interface MobileLoopRounds {
  protocol: number;
  rounds: Record<string, MobileLoopRound>;
  live?: MobileLoopRound | null;
}

export type AppUpdatePhase =
  | 'idle'
  | 'checking'
  | 'upToDate'
  | 'available'
  | 'downloading'
  | 'ready'
  | 'installing'
  | 'failed';

/** GitHub #101: one row of the disk cleanup window (the host's disk_cleanup/plan.rs `Candidate`). */
export interface DiskCleanupRow {
  id: string;
  kind: 'child' | 'kept' | 'bot' | 'leftover' | 'cache';
  title: string;
  detail: string;
  path: string;
  bytes: number;
  lastUsed?: number | null;
  uncommitted: boolean;
  unmerged: boolean;
  busy: boolean;
  pinned: boolean;
  selected: boolean;
  parent?: string | null;
}

/** `GET /m1/disk-cleanup`. */
export interface DiskCleanupScan {
  available: boolean;
  free?: number | null;
  minimum: number;
  rows: DiskCleanupRow[];
  refused: number;
}

/** `POST /m1/disk-cleanup` `{ action: 'apply', ids }`. */
export interface DiskCleanupApplied {
  removed: string[];
  failed: { id: string; title: string; reason: string }[];
  freed: number;
  free?: number | null;
  minimum: number;
  retry: number;
}

export interface MobileAppUpdate {
  phase: AppUpdatePhase;
  current: string;
  available?: string;
  notes?: string;
  /** 0…1, while downloading. */
  progress?: number;
  error?: string;
  /** Requests running now. */
  running: number;
}

export interface LogActivity {
  id: string;
  kind: string;
  state: string;
  summary: string;
  toolName?: string;
  output?: string;
  /** Tool wall-clock time, shown next to the activity. */
  durationMs?: number;
  provider?: string;
}

export interface LogEntry {
  id: string;
  kind: LogEntryKind;
  text: string;
  timestamp: string;
  provider?: string;
  activity?: LogActivity;
  /** MC-523: where a request was sent from; absent on an older host and for a request kept from before it. */
  source?: RequestSource;
}

/** MC-523: what sent a request (`desktop`, `phone`, `web`, …) and its device's name. */
export interface RequestSource {
  kind: string;
  name?: string;
}

export interface PermissionField {
  label: string;
  value: string;
}

export interface QuestionOption {
  label: string;
  description: string;
}

export interface Question {
  header: string;
  question: string;
  multiSelect: boolean;
  options: QuestionOption[];
}

export interface Questionnaire {
  allowPartial?: boolean;
  questions: Question[];
}

export interface MobilePermission {
  id: string;
  runId: string;
  toolName: string;
  title: string;
  headline?: string;
  fields: PermissionField[];
  summary: string;
  canAllow: boolean;
  questionnaire?: Questionnaire;
  /** The Markdown plan of a Claude plan approval (ExitPlanMode), answered with `answerPlan`. */
  plan?: string;
  /** ISO 8601, when the host received the request (plan approvals and Antigravity cards). */
  receivedAt?: string;
  /**
   * What a finished Antigravity turn was refused (`toolName: "AntigravityPermission"`),
   * answered with `respondPermission` and `always`. Read through `antigravityActions`.
   */
  antigravity?: MobileAntigravityCard;
}

/** The kind of a refused Antigravity action; the phone reads any other value as `other`. */
export type MobileAntigravityKind = 'command' | 'url' | 'file' | 'other';

export interface MobileAntigravityAction {
  kind: MobileAntigravityKind;
  /** agy's permission name (`command`, `write_file`, …), or the tool name without a rule. */
  action: string;
  displayName: string;
  /** The whole command, the domain or the path, when agy said it. */
  target?: string;
  /**
   * The `permissions.allow` rule allowing this action; absent when no rule can. agy's rules
   * are prefixes: a command rule allows every command starting with it.
   */
  rule?: string;
  /**
   * true when the rule may be allowed only once (the command chains, pipes, redirects or
   * may destroy data): the card offers no 항상 허용, and the host refuses `always`.
   */
  onceOnly?: boolean;
  /**
   * Why, with `onceOnly`: `risky` (chains, pipes, redirects or may destroy data),
   * `interpreter` (a shell, interpreter or wrapper running code) or `agyFolder` (it
   * touches Antigravity's own .gemini folder). It picks the card's words; absent from an
   * older host, and a value this phone does not know reads as absent.
   */
  onceOnlyReason?: MobileAntigravityOnceReason;
}

/** Why a rule may be allowed only once (`onceOnlyReason`). */
export type MobileAntigravityOnceReason = 'risky' | 'interpreter' | 'agyFolder';

export interface MobileAntigravityCard {
  actions: MobileAntigravityAction[];
}

/** The plan card's four answers (`POST /m1/sessions/{id}/plan`). */
export type PlanDecisionKind = 'approveAutoEdit' | 'approveConfirmEach' | 'revise' | 'cancel';

export interface QueuedItem {
  id: string;
  text: string;
  /**
   * 바로 실행 (host 0.4.47+): "worktree" — a new worktree child of the pane's agent; "here" — this pane now; "unavailable" — a
   * dimmed button whose reason is `runNowReason`. Absent: no button (a held row after the first, or an old host).
   */
  runNow?: 'worktree' | 'here' | 'unavailable';
  /** With "unavailable": "turn" (the current task), "held" (held items first), "update" (a CLI update), "agent" (pick another agent on the computer). */
  runNowReason?: 'turn' | 'held' | 'update' | 'agent';
  /** MC-49 ("queueEdit"): a row delegation holds for the pane, never edited, moved or removed. */
  held?: boolean;
  /** MC-49 ("queueEdit"): an allowed card's follow-up, whose words are never edited (it still moves). */
  locked?: boolean;
}

/** MC-49 ("queueEdit"): where `queue/{itemId}/move` puts a row: at a place (0 the head) or just before another row. */
export type QueuePlace = { to: number } | { before: string };

export interface MobileUsage {
  model?: string;
  contextUsedTokens?: number;
  contextWindowTokens?: number;
  contextPercent?: number;
  totalTokens?: number;
  costUSD?: number;
}

export interface SettingOption {
  id: string;
  label: string;
  /** Drawn next to the label; a style that is not bundled carries its source here. */
  badge?: string;
}

/**
 * One choosable style ("style"). `source` stays a plain string so a word this app does
 * not know can never read as `bundled`, which is the one value that goes unbadged, and
 * it is absent on `cli` alone — the word for running no style at all.
 */
export interface StyleOption {
  id: string;
  label: string;
  source?: string;
}

export interface MobileSettingsOptions {
  models: SettingOption[];
  permissionModes: SettingOption[];
  efforts: SettingOption[];
  mightyStyles: SettingOption[];
  /** Approved and bundled styles this pane may run; absent on a host without "style". */
  styles?: StyleOption[];
}

export interface MobileSettings {
  /** False while the pane is running; the host answers 409 to writes. */
  editable: boolean;
  model: string;
  permissionMode: string;
  effort?: string;
  agentViewMode: string;
  mightyStyle: string;
  /** Absent on a host without "style". */
  styleId?: string;
  options: MobileSettingsOptions;
}

/** One coloured run of text inside a status line. */
export interface StatusSegment {
  text: string;
  /** `#RRGGBB`; anything else is dropped by the sanitiser. */
  fg?: string;
  bold?: boolean;
}

export interface StatusLine {
  lines: StatusSegment[][];
}

export interface RateLimit {
  label: string;
  usedPercent: number;
  resetsAt?: string;
}

/**
 * One block of a Mighty run. `kind` and `status` stay plain strings: the contract fixes
 * the words the host uses today, and a word it adds later must render neutrally instead
 * of being forced into one we know.
 */
export interface MobileBlock {
  id: string;
  kind: string;
  title: string;
  status: string;
  /** What the block was asked: a child's prompt, or the request itself on `main`. */
  summary?: string;
  /** Up to `MAX_BLOCK_OUTPUT` characters. */
  output?: string;
  durationMs?: number;
  /** Model label projected from the Mac's request node; present only on `main` blocks. */
  nodeModelLabel?: string;
  /**
   * The block's most recent steps, oldest first, while it is still running or waiting;
   * absent once it settles and on a host that predates the field.
   */
  activity?: string[];
  /** `true` for a background sub-agent and every task block; a host that predates the field omits it. */
  background?: true;
  /** A task block's last output lines (at most `BACKGROUND_OUTPUT.maxLines`); the output file itself is never sent. */
  outputTail?: string[];
  /** Claude's reply to the task's notice, clipped like `output`. */
  noticeReply?: string;
  /** The role view (`roles=1`): who the block is. Absent from a host that does not send it. */
  role?: MobileBlockRole;
  /** The role view: the block's compact row (a request's background sub-agent or command, a sub-agent still running). */
  card?: MobileBlockCard;
  /** The role view: the line over the rows this block delegated to. */
  delegate?: MobileDelegateLine;
}

/** A word in its ink: a design token name (`taskText`, `agentText`, `ink2`, `steerText`, …) the phone maps onto its palette. */
export interface MobileInkedText {
  text: string;
  ink: string;
}

/** Who a block is, in the desktops' words (`FlowRoles`). */
export interface MobileBlockRole {
  /** `lead`, `subagent` or `task`; a word this app does not know draws in the neutral ink. */
  name: string;
  /** The role's ink, or a custom agent's own colour, as a design token name. */
  ink: string;
  /** One line: the lead's model and effort, a sub-agent's "Explore · Haiku 5.5", a background command's "작업 · <command>". */
  identity?: string;
  /** `background`, `fork`, `worktree`, in that order. */
  marks?: string[];
  /** The whole identity in one line, for a screen reader. */
  summary: string;
}

/** A finished background block's full copy in a notice run: where its compact row leads. */
export interface MobileCopyRef {
  runId: string;
  blockId: string;
}

/** A compact row (`FlowCard`): what it does now, and its figures around a time the phone keeps against its own clock. */
export interface MobileBlockCard {
  activity?: string;
  /** The figures' words before the time ("실행 중"; a command's "종료 코드 0"). */
  before: string[];
  /** And after it ("도구 3", "토큰 12K"). */
  after: string[];
  /** Milliseconds since 1970: the time runs from here while the block runs, and to `endedAt` once it ended. */
  startedAt?: number;
  endedAt?: number;
  /** Sub-agents under it. */
  nested?: number;
  copy?: MobileCopyRef;
  /** The step of the request's plan it was launched in ("2. 노트 작성"); absent otherwise and from older hosts. */
  step?: string;
}

/** One step of a request's plan (`FlowSteps.Progress.Row`). */
export interface MobileProgressRow {
  waitingMs?: number;
  /** The step's index among the request's steps. */
  index: number;
  /** "3. 버전 커밋"; the step in progress reads what it is doing while it runs. */
  text: string;
  state: 'done' | 'current' | 'pending' | 'stopped' | 'failed';
  /** Milliseconds since 1970: when it began and ended. */
  startedAt?: number;
  endedAt?: number;
}

/** A request's progress (`FlowSteps.Progress`): the panel pinned over the session's Mighty view. */
export interface MobileProgress {
  outcome?: string;
  /** "진행 상황". */
  title: string;
  /** "요청 27". */
  heading: string;
  /** The request's first line. */
  request: string;
  stateWord: string;
  /** A status bucket, or `waiting` while the request awaits its notices. */
  status: string;
  /** "2/3"; absent for a request without a plan. */
  count?: string;
  rows: MobileProgressRow[];
  /** Steps the rows leave out, and the line that counts them. */
  hidden: number;
  more?: string;
  /** The activity still goes on: the time of the step in progress runs on the phone's clock. */
  running: boolean;
  /** The background work the request started (commands and sub-agents), running ones first; absent when there is none and from older hosts. */
  background?: MobileProgressBackground[];
  /** Background lines past the host's cap, and counted in the section's total. */
  backgroundHidden?: number;
}

/** A background line of the progress panel (`FlowSteps.ProgressBackground`): a command or a sub-agent the request started. */
export interface MobileProgressBackground {
  id: string;
  text: string;
  /** A sub-agent, not a command. */
  agent: boolean;
  state: MobileProgressRow['state'];
  /** Milliseconds since 1970: when it began and ended. */
  startedAt?: number;
  endedAt?: number;
}

/** The line over the rows a block delegated to (`FlowDelegation`). */
export interface MobileDelegateLine {
  head: string;
  parts?: MobileInkedText[];
  /** The model the sub-agents share, or how many they are on: drawn in the sub-agent ink. */
  model?: string;
  /** "2/3 실행 중" while any of them runs: drawn in the running blue. */
  progress?: string;
  /** The whole line, for a screen reader. */
  text: string;
}

/** The way back where a request's result will come, while it is not there (`FlowReturn`). */
export interface MobileReturn {
  text: string;
  /** Something it handed work to still runs. */
  waiting: boolean;
}

/** One consultation of the advisor. */
export interface MobileAdvisorRow {
  id: string;
  caller: string;
  ink: string;
  /** Milliseconds since 1970 when it was asked. */
  at?: number;
  /** Whole seconds the reply took, once it came. */
  seconds?: number;
  /** Where in the caller's work, and how it ended. */
  line: string;
  state: string;
}

/** A run's advisor (`FlowAdvisor`). */
export interface MobileAdvisor {
  header: string;
  /** `consulting` or `onCall` while the run goes on; absent once everything ended. */
  state?: string;
  rows: MobileAdvisorRow[];
  /** Every consultation seen, more than `rows` once older ones were let go. */
  calls: number;
  totals: string;
  /** The reply went to Claude encrypted, and nothing of it is shown. */
  note?: string;
  /** What it says in its rows' place before any consultation. */
  empty?: string;
}

/** One row of the session log: when (milliseconds since 1970), who, in whose ink, and what. */
export interface MobileFlowLogRow {
  id: string;
  at: number;
  who: string;
  ink: string;
  what: string;
}

/** The session log strip (`FlowLog`): the status line in parts, and the newest activity's last rows. */
export interface MobileFlowLog {
  status: MobileInkedText[];
  rows: MobileFlowLogRow[];
}

export interface MobileMightyRun {
  id: string;
  /** What was asked; shown as a one-line preview. */
  input: string;
  /** MC-523: where the request was sent from; absent on an older host. */
  source?: RequestSource;
  /** The style's own name for the request; for a notice run, its heading ("백그라운드 작업 완료 · lint"), absent from older hosts. */
  title?: string;
  status: string;
  blocks: MobileBlock[];
  /**
   * The run's final answer, up to `MAX_RUN_RESULT` characters. Only the newest run
   * carries it, once it has settled; absent on older runs and on a Mac that predates it.
   */
  result?: string;
  /** Older blocks the phone dropped to keep the list drawable; absent when none were. */
  omittedBlocks?: number;
  /**
   * `true` for Claude's reply to finished background work: not a request, so it takes no request
   * number, and its blocks are copies of the finished background blocks. A host that predates it omits it.
   */
  noticeRun?: true;
  /**
   * Background work of the request that still runs after its own turn (a notice run carries its request's): unless
   * the run awaits notices (`awaitingNotice`, which an older host never sends), its result card reads 현재까지의 결과
   * with this count meanwhile. A positive integer; absent when none (and from older hosts).
   */
  backgroundWaiting?: number;
  /**
   * Each full `result` can carry up to `MAX_RUN_RESULT_FILES` verified files from its own checkout.
   * Earlier cards share one additional list of that size, newest first, when the reply fits.
   * Omitted when no files were found or the host predates file lists.
   */
  resultFiles?: MobileResultFile[];
  /**
   * MC-429: the host's mark (16 hex digits) of the folder `resultFiles` were checked in. A result link sends it back, so the
   * host opens nothing once the pane has moved to another folder. Older hosts omit it.
   */
  resultFolder?: string;
  /** The matching final assistant log entry ID, when known and the reply fits. Older hosts omit it. */
  resultEntryId?: string;
  /**
   * The request awaits the notices of background work it started (the host's `BackgroundNoticeRuns.awaitingNotice`):
   * its result card is the 알림 대기 block. Absent otherwise (and from older hosts).
   */
  awaitingNotice?: MobileAwaitingNotice;
  /** The role view: the way back where the result will come, while it is not there. */
  returning?: MobileReturn;
  /** The role view: a request's progress (never a notice run's); absent from older hosts. */
  progress?: MobileProgress;
  /** The role view: the run's advisor. */
  advisor?: MobileAdvisor;
}

/** One file a run's result names: `path` is workspace-relative, `/`-joined — what the file preview route takes. */
export interface MobileResultFile {
  path: string;
  /** The line the result pointed at, when it gave one. */
  line?: number;
}

/** A request's 알림 대기 block: how many of its background tasks' notices are in, of how many, and each task. */
export interface MobileAwaitingNotice {
  delivered: number;
  total: number;
  /** Each task by title and its bucketed status: `running` until its notice came, then how it ended. */
  tasks: { title: string; status: string }[];
}

/**
 * One background task or sub-agent still running in a pane, as the Mac's strip lists it
 * (`MobileSessionDetail.backgroundWork`, running items only). Ended work is only counted on the strip
 * (`MobileSessionDetail.backgroundDone`); its blocks are in a notice run's diagram.
 * The output file's path never travels, only the last lines the host read of it.
 */
export interface MobileBackgroundWork {
  id: string;
  /** `agent`: a background sub-agent; `run`: a background command. */
  kind: 'agent' | 'run';
  title: string;
  status: 'running';
  /** ISO 8601, as the CLI reported the start. */
  startedAt: string;
  /** The command a run runs, or the first line of a sub-agent's prompt. */
  command?: string;
  /** A run's last output lines (at most `BACKGROUND_OUTPUT.maxLines`). */
  outputTail?: string[];
}

/** One Ouroboros skill the host offers as a button. */
export interface OuroborosAction {
  skill: string;
  title: string;
  help: string;
}

export interface MobileOuroboros {
  /** Phase id (`goal`, `interview`, …); an unknown one is shown as it arrived. */
  phase: string;
  /** False while a prerequisite (plugin, uvx) is missing on the Mac. */
  ready: boolean;
  /** Skills whose prompt carries what the user typed; the rest go out bare. */
  takesText: string[];
  next: OuroborosAction[];
  all: OuroborosAction[];
}

/**
 * The style behind a guided pane (contract 7.3). `source` and `tint` stay plain strings:
 * the phone maps the words it knows and falls back for the rest, so only the exact word
 * `bundled` goes without a source badge and an unknown palette draws in the accent.
 */
export interface StylePanelStyle {
  id: string;
  name: string;
  source: string;
  tint?: string;
}

export interface StylePhase {
  id: string;
  title: string;
  /** Counted from zero; `count` is 0 when the host sends no ordering. */
  index: number;
  count: number;
}

export interface StyleGroup {
  id: string;
  title: string;
  /** Where the group sits on the map; a group list without one is a plain list. */
  axis?: string;
  question?: string;
  selected: boolean;
  /** Action ids, in the order the manifest wrote them. */
  actions: string[];
}

/**
 * One action of the style's catalogue. `flags` keeps the host's words: a mark this app
 * does not draw is carried rather than guessed at.
 */
export interface StyleAction {
  id: string;
  title: string;
  /** Exactly one grapheme; this app has no SF Symbol renderer, so `icon` is dropped. */
  glyph?: string;
  help: string;
  scope?: string;
  takesText: boolean;
  /** A UI hint only: the chip is disabled while the composer is empty. */
  requiresText: boolean;
  flags: string[];
  /** True on the first entry of `next`. */
  prominent: boolean;
}

/**
 * Read-only information a built-in capability produced; the phone cannot open files.
 * Always an empty list from a v7 host (contract 7.3), still read for an older one.
 */
export interface StyleAttachment {
  id: string;
  title: string;
  detail?: string;
  readOnly: boolean;
}

export interface StyleSetup {
  ready: boolean;
  missing: string[];
  hint?: string;
  /** Shown as text. There is no route that runs it from the phone (contract 4.6). */
  installCommand?: string;
}

export interface StylePresentation {
  headerTitle: string;
  source: string;
  tint?: string;
}

/**
 * One background task a `taskList` widget carries (§1.17, v6). The times are the host
 * pane's own ISO 8601 stamps, so the phone works the elapsed time out against its clock.
 */
export interface StyleTaskItem {
  text: string;
  kind: 'agent' | 'shell' | 'other';
  status: 'running' | 'completed' | 'failed' | 'stopped' | 'unknown';
  startedAt: string;
  endedAt?: string;
}

/**
 * One rendered state widget — a closed vocabulary (§1.16; `taskList` since v6, §1.17).
 * The Mac evaluates state sources and sends the results; the phone just renders.
 * A progress bar's `value` is the count done and `total` the whole count.
 */
export type StyleWidget =
  | { kind: 'progressBar'; value: number; total?: number }
  | { kind: 'list'; items: string[] }
  | { kind: 'label'; text: string }
  | { kind: 'taskList'; items: StyleTaskItem[] };

/**
 * `MobileMighty.panel` — everything one guided pane draws. Present only when the pane is
 * actually running an approved or bundled style, so its absence means a plain CLI pane.
 */
export interface StylePanel {
  style: StylePanelStyle;
  phase?: StylePhase;
  groups: StyleGroup[];
  /** The whole catalogue; `groups` and `next` decide what reaches the screen. */
  actions: StyleAction[];
  /** Action ids in order; the first is the prominent one. */
  next: string[];
  recommended?: string;
  attachments: StyleAttachment[];
  setup: StyleSetup;
  /** The panel's bottom line, with `{phase}` already substituted. */
  guidance?: string;
  presentation: StylePresentation;
  /** Computed state widgets, at most one per source (§1.16). */
  widgets?: StyleWidget[];
}

export interface MobileMighty {
  style: string;
  /** The last 20 requests, oldest first. */
  runs: MobileMightyRun[];
  /** The style actually running, or absent on a host without "style". */
  styleId?: string;
  panel?: StylePanel;
  /**
   * Set by the normaliser, not by the wire: the host sent a `panel` this app could not
   * read. It is kept apart from `panel` being absent, which simply means a CLI pane.
   */
  panelUnreadable?: boolean;
  ouroboros?: MobileOuroboros;
  /**
   * The runs carry the role view's fan-out (`roles=1` on a Claude pane): a request holds its background blocks, so the phone
   * draws them there as compact rows instead of leaving them to their notice run.
   */
  fanOut?: true;
  /** The role view's session log strip: its status line and last rows. */
  log?: MobileFlowLog;
}

/** Body of `POST /guided`; `text` is left out when the action takes none. */
export interface GuidedRequest {
  styleId: string;
  actionId: string;
  text?: string;
  /**
   * Set against a host without the "style" capability, whose route only knows the old
   * `{style, skill}` body and answers 400 to anything else. Only `ouroboros` reaches
   * it, because that host sends no other style's panel this app reads (contract 7.4, 7.5).
   */
  legacy?: boolean;
}

export interface UploadTicket {
  protocol: number;
  uploadId: string;
  chunkSize: number;
}

export interface ChunkReceipt {
  protocol: number;
  ok: boolean;
  received: number;
}

export interface UploadAttachment {
  id: string;
  name: string;
  size: number;
}

export interface CompletedUpload {
  protocol: number;
  attachment: UploadAttachment;
}

/** A command in the pane's terminal waiting for input (docs/terminal-prompts.md). */
export type TerminalPromptKind = 'yesNo' | 'secret' | 'text' | 'choice';
export type TerminalPromptAnswerKind = 'yes' | 'no' | 'text' | 'up' | 'down' | 'enter' | 'space';
export interface TerminalPrompt {
  id: string;
  handle: string;
  text: string;
  options: string[];
  kind: TerminalPromptKind;
  defaultYes?: boolean;
}

/**
 * MC-53 ("bodyDelta"): what a detail asked with `bodySince` says of its entries: the window's revision (the next `bodySince`), whether
 * `entries` are the window whole (`full`) or only what changed since the window named (`delta`, built on `since`), how many entries
 * the window holds and the hash of their ids (`lib/body-delta.ts` `idsHash`).
 */
export interface MobileBodyMark {
  revision: string;
  kind: 'full' | 'delta';
  since?: string;
  count: number;
  hash: string;
}

export interface MobileSessionDetail {
  protocol: number;
  revision: number;
  session: MobileSessionSummary;
  /** The newest entries; with `body.kind === "delta"` only the changed and new ones (laid over the held window, `resolveBody`). */
  entries: LogEntry[];
  /** MC-53: the entries' mark, only from a host that lists "bodyDelta" and only when asked with `bodySince`. */
  body?: MobileBodyMark;
  permissions: MobilePermission[];
  terminalPrompt?: TerminalPrompt;
  queued: QueuedItem[];
  usage?: MobileUsage;
  elapsedSeconds?: number;
  /** True when entries older than the first one are still on the host. */
  hasOlder?: boolean;
  settings?: MobileSettings;
  /** Present only on a pane in Mighty view, on a host that advertised "mighty". */
  mighty?: MobileMighty;
  statusLine?: StatusLine;
  rateLimits?: RateLimit[];
  /** The composer's "send to" targets; only on a Claude pane that offers any (docs/mobile-remote.md). */
  askTargets?: AskTargetOption[];
  /** The target this pane's sends go to now; absent for Claude. */
  askTarget?: string;
  /** Background work still running, as the Mac's strip lists it; absent when none runs. Read through `parseBackgroundWork`. */
  backgroundWork?: MobileBackgroundWork[];
  /** How many of the pane's background tasks ended, as the Mac's strip counts them; sent with the strip (0 included),
   *  absent when it does not show and from older hosts. Read through `parseBackgroundDone`. */
  backgroundDone?: number;
  /** MC-34: what the pane's sandbox refused lately, oldest first; absent when nothing was. */
  sandboxBlocked?: MobileSandboxBlock[];
  /** MC-48: the pane's newest verification receipt (without the commands' output); absent when none ran and from older hosts. */
  verify?: MobileVerifyReceipt;
}

/** MC-48: a verification after an agent's turn: where it stands, how many rounds ran, each command's pass and time. */
export interface MobileVerifyReceipt {
  status: 'running' | 'repairing' | 'passed' | 'failed' | string;
  rounds: number;
  repairs?: number;
  maxRounds?: number;
  stopReason?: string;
  commands?: { name: string; passed: boolean; durationMs?: number; exitCode?: number; timedOut?: boolean }[];
  browserCounts?: { pages: number; consoleErrors: number; exceptions: number; failedRequests: number };
}

/** MC-34: one refusal of the pane's sandbox: `network` (a host off the allow list) or `tool` (the reviewer's deny). */
export interface MobileSandboxBlock {
  kind: string;
  what: string;
  reason: string;
  at: string;
}

export interface AskTargetOption {
  id: string;
  label: string;
}

export interface EntriesPage {
  protocol: number;
  entries: LogEntry[];
  hasMore: boolean;
}

export interface MobileCommand {
  name: string;
  description: string;
  /** Where the host found the command; one of {@link CommandSource} when it is known. */
  source: string;
  argumentHint?: string;
  /** When present the phone handles the command itself instead of inserting text. */
  action?: string;
}

export interface CommandsResponse {
  protocol: number;
  commands: MobileCommand[];
}

export interface CommandResponse {
  protocol: number;
  ok: boolean;
  /** Body of `usage` / `help`. */
  message?: string;
}

export interface MobileSavedPrompt {
  id: string;
  name: string;
  text: string;
  scope: 'workspace' | 'all';
}

export interface MobileSavedPromptsResponse {
  protocol: number;
  prompts: MobileSavedPrompt[];
}

export interface MobilePromptSendResponse {
  protocol: number;
  accepted: 'started' | 'queued';
  outcome: 'started' | 'queued';
  text: string;
  entryId?: string;
  runId?: string;
  /** MC-444 ("sendOnce"): the send id this answers, and whether it answered a send that already arrived (nothing ran again). */
  sendId?: string;
  repeat?: boolean;
}

/**
 * At least one field must be set; the host rejects an empty patch with 400. Values stay
 * plain strings: the host owns the allowed set and answers 400 for anything outside it,
 * so the phone forwards the chosen id instead of quietly replacing it.
 */
export interface SettingsPatch {
  model?: string;
  permissionMode?: string;
  effort?: string;
  agentViewMode?: string;
  mightyStyle?: string;
  /** When present the host ignores `mightyStyle` (contract 7.5). */
  styleId?: string;
}

export interface SubmitOptions {
  mode?: SubmitMode;
  /** Upload ids that finished `/complete`; each may be used once. */
  attachments?: string[];
  /** MC-444 ("sendOnce"): this send's own id, the same when the same send goes again after an unclear failure. */
  sendId?: string;
}

/**
 * `/m1/sessions/{id}/submit` and `guided`. Every host sends `accepted` as the outcome word;
 * a host with natural submit adds `outcome` and, only for a request that started at once,
 * the ids of its user entry and Mighty run (on the Mac the two are the same id). Read it
 * through `parseSubmitResponse` (lib/pending.ts): an old answer without the new fields, an
 * unknown word or a stray type is still accepted the way the shared rule says.
 */
export interface SubmitResponse {
  protocol: number;
  accepted: SubmitAccepted;
  outcome?: SubmitAccepted;
  entryId?: string;
  runId?: string;
  /** MC-444: the send id this answers ("sendOnce" hosts). */
  sendId?: string;
  /** MC-444: true when this send had already arrived: the answer is the first one's and nothing ran again. */
  repeat?: boolean;
}

export interface StopResponse {
  protocol: number;
  stopped: boolean;
}

export interface OkResponse {
  protocol: number;
  ok: boolean;
}

/** `POST /m1/sessions/{id}/queue/{itemId}/run-now`. */
export interface RunNowResponse extends OkResponse {
  ran?: 'worktree' | 'here';
}

export interface CreateSessionResponse {
  protocol: number;
  sessionId: string;
  /** The new pane works in its own worktree (the workspace's setting on the Mac chose one). */
  worktree?: boolean;
  /** One line to show: where the worktree pane works, or why a worktree could not be made and the pane works in the folder. */
  notice?: string;
}

export interface QuestionAnswer {
  selectedOptions: string[];
  customText?: string;
}

/** Keys are the question text, values the chosen option labels. */
export type QuestionAnswers = Record<string, QuestionAnswer>;

// ------------------------------------------------------------------ files ("files")

/** `GET /m1/workspaces/{id}/files`: a folder, at most this many entries. */
export const MAX_FILE_ENTRIES = 2000;

export type FileEntryKind = 'folder' | 'file' | 'symlink-folder' | 'symlink-file';

export interface FileEntry {
  name: string;
  /** Under the workspace root, `/`-separated; what `path=` takes back. */
  relativePath: string;
  kind: FileEntryKind;
  /** Bytes; files only. */
  size?: number;
  /** ISO-8601. */
  modified?: string;
  /** A heavy or generated folder the Mac dims (`node_modules`, `.git`, …). */
  noise: boolean;
}

export interface FileListing {
  protocol: number;
  workspaceId: string;
  path: string;
  entries: FileEntry[];
  truncated: boolean;
}

export type FilePreviewType = 'source' | 'markdown' | 'image' | 'unsupported';
export type UnsupportedReason = 'binary' | 'notRegularFile' | 'tooLarge' | 'undecodable';

/** `GET /m1/workspaces/{id}/file`: which optional fields are present follows `type`. */
export interface FilePreview {
  protocol: number;
  workspaceId: string;
  path: string;
  name: string;
  size: number;
  modified?: string;
  type: FilePreviewType;
  /** `source` only: the Mac highlighter's language, `plain` for unhighlighted text. */
  language?: string;
  /** `source`/`markdown`: the decoding the Mac used, e.g. "UTF-8", "CP949 (EUC-KR)". */
  encoding?: string;
  text?: string;
  /** Only the start of the file is in `text` (512 KiB, less when escaping would overflow). */
  truncated?: boolean;
  lineCount?: number;
  /** `image`: the thumbnail's own format. */
  mime?: 'image/jpeg' | 'image/png';
  /** The image's own size: pixels, or points for svg and pdf. */
  width?: number;
  height?: number;
  thumbnailWidth?: number;
  thumbnailHeight?: number;
  /** The thumbnail, base64 (at most 2048 px on its long side and 512 KiB). */
  data?: string;
  reason?: UnsupportedReason;
  /**
   * `source`/`markdown`, asked with `changes: true` ("fileChanges"): what the request changed in the file; absent when
   * there is no diff to show.
   */
  changes?: FileChanges;
}

/** One line of a hunk: `" "` context, `"+"` added, `"-"` removed; `noNewline` marks a last line without a line break. */
export interface FileDiffLine {
  op: ' ' | '+' | '-';
  text: string;
  noNewline?: boolean;
}

/** A unified-diff hunk; a side with no lines starts at the line before it (0 at the top of the file). */
export interface FileDiffHunk {
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  lines: FileDiffLine[];
}

/**
 * A preview's `changes`: against the original the run kept before it first changed the file (`run`) or the
 * repository's HEAD (`head`). `added`/`removed` count the whole change even when `truncated` cut the hunks.
 */
export interface FileChanges {
  base: 'run' | 'head';
  hunks: FileDiffHunk[];
  added: number;
  removed: number;
  truncated: boolean;
  unchanged: boolean;
  /** The run whose original was the base (`run`). */
  runId?: string;
  /** HEAD's short commit (`head`); absent in a repository with no commit yet. */
  headSha?: string;
  /** The run created the file, or HEAD does not have it: every line is added. */
  created?: boolean;
}

/** `filePreview`'s `changes=1` ("fileChanges"): the pane and run whose kept originals count, each optional. */
export interface FileChangesRequest {
  session?: string;
  run?: string;
  /** MC-429: the run's `resultFolder`, sent only with both `session` and `run`. */
  folder?: string;
}

/** The `code` a refused file request carries beside its message. */
export type FileErrorCode =
  | 'workspaceNotFound'
  | 'notFound'
  | 'outsideWorkspace'
  | 'notReadable'
  | 'notDirectory'
  | 'badPath';

// ─────────────────────────────── 화면 공유 (BETA) ───────────────────────────────
// docs/relay.md "화면 공유 시그널링". The Mac decides everything that matters; these
// types only describe what it says and what the phone is allowed to ask for.

/** Per-phone grant the Mac enforces. A newly paired phone starts at `none`. */
export type ScreenGrant = 'none' | 'view' | 'control';
/** A live session is either watched or driven; `control` needs a fresh signature. */
export type ScreenMode = 'view' | 'control';
/** Negotiated video codec. HEVC is excluded on purpose. */
export type ScreenCodec = 'H264' | 'VP9' | 'AV1';
/** What the phone is on right now, which picks the quality ceiling. */
export type ScreenNetwork = 'wifi' | 'cellular';
/** The ICE path that actually carried the video, as `getStats` reports it. */
export type ScreenCandidateType = 'host' | 'srflx' | 'prflx' | 'relay';

/** One attached display the Mac offers. */
export interface ScreenDisplay {
  displayId: number;
  width: number;
  height: number;
  main: boolean;
}

/** The ceiling for this session: Wi-Fi up to 1080p30, mobile data up to 720p15. */
export interface ScreenQuality {
  width: number;
  height: number;
  fps: number;
  maxBitrateKbps: number;
}

/** A TURN/STUN server, with credentials the relay minted and the Mac forwarded. */
export interface ScreenIceServer {
  urls: string | string[];
  username?: string;
  credential?: string;
}

/** `GET /m1/screen-share/state`'s `screenShare` object. */
export interface ScreenShareState {
  /** The Mac's allow-list flag for this phone; false for a newly paired one. */
  allowed: boolean;
  grant: ScreenGrant;
  /** Always true while the feature ships as BETA. */
  isBeta: boolean;
  displays: ScreenDisplay[];
  /** Present only when `grant` is `control`; signed once per control session. */
  controlChallengeB64?: string;
  /**
   * The fingerprint of the control key the Mac stores for this phone, when it stores one.
   * Not a secret: the phone compares it with its own key's to decide whether to enrol.
   */
  controlKeyFingerprint?: string;
  iceServers?: ScreenIceServer[];
  /** 600 in control, 1800 in view-only. */
  idleTimeoutSeconds?: number;
  /**
   * True when the Mac draws a marker at a `tap` that carries `marker` and echoes its id, so
   * tap-to-visible can be timed on a moving screen. Absent from older Macs.
   */
  tapMarker?: boolean;
}

export interface ScreenShareStateResponse {
  screenShare: ScreenShareState;
}

/** `POST /m1/screen-share/sessions` body. */
export interface ScreenSessionRequest {
  mode: ScreenMode;
  displayId: number;
  /** ECDSA DER over `controlChallengeB64`, base64. Control sessions only. */
  controlSignatureB64?: string;
  network: ScreenNetwork;
  /** What this phone can decode, from `getCapabilities`. */
  decodes: ScreenCodec[];
}

export interface ScreenSessionResponse {
  sessionId: string;
  mode: ScreenMode;
  displayId: number;
  codec: ScreenCodec;
  quality: ScreenQuality;
}

/** `POST /m1/screen-share/control-key` reply. */
export interface ScreenControlKeyResponse {
  fingerprint: string;
}

/** Why the Mac refused a session or a control key; `4xx {"error":{"reason":…}}`. */
export type ScreenRejectReason =
  | 'legacy-client'
  | 'device-not-allowed'
  | 'insufficient-grant'
  | 'control-signature'
  | 'concurrency-limit'
  | 'screen-permission'
  | 'lock-screen'
  | 'secure-input'
  | 'session-stopped'
  | 'bad-request'
  | 'control-key-present'
  | 'control-key-pending'
  | 'control-key-not-confirmed';

export const SCREEN_REJECT_REASONS: readonly ScreenRejectReason[] = [
  'legacy-client',
  'device-not-allowed',
  'insufficient-grant',
  'control-signature',
  'concurrency-limit',
  'screen-permission',
  'lock-screen',
  'secure-input',
  'session-stopped',
  'bad-request',
  'control-key-present',
  'control-key-pending',
  'control-key-not-confirmed',
] as const;

/** Why a session stopped on its own. */
export type ScreenEndReason =
  | 'user-stop'
  | 'background'
  | 'peer-failed'
  | 'idle-timeout'
  | 'peer-left'
  | 'display-gone';

/** Why the Mac cut everything off. The Mac has already stopped; this only explains it. */
export type ScreenKillReason =
  | 'revoked'
  | 'grant-downgrade'
  | 'rekey-pairing'
  | 'kill-switch'
  | 'lock-screen'
  | 'secure-input'
  | 'concurrency-limit';

export const SCREEN_KILL_REASONS: readonly ScreenKillReason[] = [
  'revoked',
  'grant-downgrade',
  'rekey-pairing',
  'kill-switch',
  'lock-screen',
  'secure-input',
  'concurrency-limit',
] as const;

/** Idle limits the contract fixes: 10 min driving, 30 min watching. */
export const SCREEN_IDLE_TIMEOUT_CONTROL_SECONDS = 600;
export const SCREEN_IDLE_TIMEOUT_VIEW_SECONDS = 1800;
/** The phone ends a session this long after the app leaves the foreground. */
export const SCREEN_BACKGROUND_GRACE_SECONDS = 30;
/** One plaintext signalling JSON stays well under the relay's 1 MiB frame. */
export const SCREEN_SIGNAL_MAX_BYTES = 64 * 1024;
/** Clipboard limit, both directions, before compression. */
export const SCREEN_CLIPBOARD_MAX_BYTES = 1024 * 1024;

/** The work map's lanes, in the order the host lists them (docs/work-map.md). */
export type WorkMapLane = 'mac' | 'windows' | 'phone' | 'ci' | 'etc';
export type WorkMapStatus = 'released' | 'releasing' | 'unreleased';

/** A commit; the phone gets `filesCount` and never the file list. */
export interface WorkMapCommit {
  sha: string;
  date: string;
  lanes: WorkMapLane[];
  scope: string | null;
  subject: string;
  filesCount: number;
}

/** A request the user sent from an open run window of this workspace. */
export interface WorkMapRequest {
  id: string;
  paneId: string;
  text: string;
  date: string | null;
  commits: string[];
}

export interface WorkMapTopic {
  title: string;
  summary: string;
  lanes: WorkMapLane[];
  commits: string[];
  requests: string[];
}

export interface WorkMapVersion {
  /** A tag name ("v0.4.48") or "next"; the key of the summary cache. */
  key: string;
  version: string | null;
  tag: string | null;
  date: string | null;
  status: WorkMapStatus;
  releaseStep: string | null;
  rangeEnd: string;
  total: number;
  truncated: boolean;
  counts: Partial<Record<WorkMapLane, number>>;
  commits: WorkMapCommit[];
  topics: WorkMapTopic[] | null;
  topicsStale: boolean;
  summaryError: string | null;
  requests: WorkMapRequest[];
}

/** `GET /m1/workspaces/{id}/workmap` ("workMap"); `reason` explains `available: false`. */
export interface WorkMap {
  available: boolean;
  reason: 'notGit' | 'remote' | 'gitFailed' | null;
  head: string | null;
  lanes: WorkMapLane[];
  summarizing: string | null;
  versions: WorkMapVersion[];
}
