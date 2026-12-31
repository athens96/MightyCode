// The frame's model as the host builds it (MightyCode.WinUI/MainWindow.WebShell.Shell.cs WebShellModel): every word and
// count comes from the WinUI frame's own rules, so the page only lays them out.
import type { PaneLayoutNode } from '../store/models';

export type Tone = 'run' | 'wait' | 'done' | 'err' | 'stop' | 'idle';

export interface Counts {
  questions: number;
  permissions: number;
  errors: number;
  running: number;
  done: number;
  stopped: number;
  idle: number;
}

/** What a pane shows wherever it is listed (WebPaneInfo). */
export interface PaneInfo {
  id: string;
  workspaceId: string;
  title: string;
  help: string;
  kind: string;
  provider: string;
  beta: boolean;
  tone: Tone;
  word: string;
  settled: boolean;
  /** The agent whose mark leads the meta line; absent for a pane that is not an agent's. */
  agent?: string;
  agentLabel?: string;
  meta: string;
  wait?: string;
  tabMark: boolean;
  waiting: number;
  /** Actual decision cards, independent of the notification dot. Zero counts are omitted. */
  pendingQuestions?: number;
  pendingPermissions?: number;
  /** First visible decision on the desktop, in the same order as the composer's cards. */
  pendingRequestId?: string;
  dashMeta: string;
  activity?: string;
  activityError: boolean;
  dashWait?: string;
  /** The branch marker's words when the pane works in its own worktree (paneWorktree.marker). */
  worktree?: string | null;
  /** Another computer's pane (the remote mirror): its strip's words (MainWindow.RemoteMirror.cs WebMirrorStrip). */
  mirror?: MirrorStrip | null;
  /** An agent pane whose terminal is open, its pane shown or closed: the header's 터미널 창 열기 button. */
  agentTerminal?: boolean;
  /** MC-26: why the pane waits for the user (the sidebar's dot, the pane's border); absent when it does not. */
  attention?: PaneAttention | null;
  /** MC-26: the TCP ports the pane's processes listen on (read while it shows). */
  ports?: number[];
  /** MC-26: the pull request of the pane's worktree branch. */
  pr?: PanePr | null;
  /** MC-28: the pane this one was forked from (its title as saved when the fork was made). */
  forkedFrom?: PaneFork | null;
  /** MC-58: the bot this pane is: its handle (without the `@`). */
  bot?: string;
  /** MC-29: the compare runs this pane started, newest first, each summed up for its card. */
  compares?: PaneCompare[];
  /** MC-33: an SSH machine's pane: its machine and folder, the ports its output named and the forwards open. */
  ssh?: PaneSsh;
  /** MC-585: what the pane under way does now; absent for one at rest. */
  now?: PaneNow;
  /** MC-585: when its run failed, today (Unix ms). */
  failedAt?: number;
}

/** MC-585: a pane under way: the step in progress (else what it waits on or did last), the steps done of all (0 of 0: none), how long. */
export interface PaneNow {
  line?: string;
  done: number;
  total: number;
  clock?: string;
  /** Unix ms. */
  since?: number;
}

/** MC-29: a compare run as its card under the pane's row shows it. */
export interface PaneCompare {
  id: string;
  title: string;
  total: number;
  running: number;
  reported: number;
  failed: number;
  merged: number;
  discarded: number;
}

/** MC-28: where a pane was forked from, as its row and strip show it. */
export interface PaneFork {
  paneId: string;
  requestId?: string | null;
  title: string;
}

/** MC-26: a pane waiting for the user: a terminal's notification or bell, a card, a setup that failed. */
export interface PaneAttention {
  kind: 'notify' | 'bell' | 'approval' | 'question' | 'setupFailed';
  text: string;
  /** "{word}: {text}". */
  help: string;
}

/** MC-26: the pull request of a pane's worktree branch. */
export interface PanePr {
  number: number;
  state: 'open' | 'draft' | 'merged' | 'closed';
  checks: 'passed' | 'failed' | 'pending' | 'none';
  url: string;
  /** "PR #12 · 열림 · 검사 통과" over its title. */
  help: string;
}

/** The strip over a mirrored pane (M/RemoteMirrorViews.swift MirrorPaneBanner): "원격 창 · ● {host}에서 실행 중 · {state}", branch and queue. */
export interface MirrorStrip {
  badge: string;
  state: string;
  tone: Tone;
  branch?: string | null;
  queued?: string | null;
  queuedHelp?: string | null;
  help: string;
}

/** One server in the sidebar (MainWindow.RemoteMirror.cs WebRemoteServers): a saved connection, or one a remote workspace still names. */
export interface RemoteServer {
  id: string;
  /** "원격 · {name}". */
  title: string;
  /** "{address} · {state}". */
  line: string;
  state: string;
  tone: Tone;
  connected: boolean;
  /** A saved connection (one that can be connected or disconnected from here). */
  known: boolean;
  help: string;
  /** MC-33: an SSH machine's header (its menu tests the connection and opens the SSH settings). */
  ssh?: boolean;
}

/** MC-33: a far side's port: offered (no `local`), or forwarded to this computer's `local`. */
export interface PaneSshPort {
  remote: number;
  local?: number;
}

/** MC-33: the SSH bar over an SSH machine's pane. */
export interface PaneSsh {
  host: string;
  dir: string;
  ports: PaneSshPort[];
  /** The terminal's connection went (its notice offers 다시 연결). */
  lost?: boolean;
}

export interface CardAction {
  action: 'merge' | 'undo' | 'discard';
  label: string;
  help?: string;
}

export interface ChildCard {
  busy: boolean;
  actions: CardAction[];
  held?: string;
  note?: string;
  noteTone?: Tone;
  kept?: string;
}

export type SidebarItem =
  | { type: 'pane'; id: string; depth: number; title?: string; stateWord?: string; stateTone?: Tone; card?: ChildCard; menu?: CardAction[] }
  | { type: 'closedChild'; id: string; depth: number; title: string; tone: Tone; stateWord: string; stateTone: Tone; card?: ChildCard; menu: CardAction[] }
  | { type: 'parentClosed'; id: string; depth: number; branch: string; count: number; help: string; label: string; name: string };

export interface SidebarWorkspace {
  id: string;
  name: string;
  path: string;
  remoteHost?: string;
  local: boolean;
  /** The connection a remote workspace runs through: it is listed under that server's header. */
  server?: string | null;
  /** A remote mirror's workspace: the host's own, named and shared there. */
  mirror?: boolean;
  /** MC-33: a folder on an SSH machine (listed under that machine's header). */
  ssh?: boolean;
  counts: Counts;
  expanded: boolean;
  items?: SidebarItem[];
}

export interface GitInfo {
  label: string;
  dirty: boolean;
  ahead: number;
  behind: number;
  help: string;
}

export interface HeaderModel {
  id: string;
  name: string;
  path: string;
  git?: GitInfo;
  remoteHost?: string;
  filesEnabled: boolean;
  filesHelp: string;
  workMapEnabled: boolean;
  workMapHelp: string;
}

export interface LayoutModel {
  workspaceId: string;
  mode: string;
  root: PaneLayoutNode;
}

export interface UsageChip {
  provider: string;
  name: string;
  /** `forecast`: where the session window is heading by its reset (MC-564). */
  words: { text: string; warning: boolean; forecast?: { text: string; warning: boolean } }[];
}

export interface StatusModel {
  machine: string;
  /** Present for a remote workspace: whether its computer is connected. */
  remote?: boolean;
  /** While a mirror workspace is shown: "원격 · {host}에서 실행 중 · {state}". */
  mirror?: string | null;
  /** MC-565: the sidebar's 작업 현황 line: every workspace's panes and those running. */
  panes: string;
  running: string;
  update?: string;
  updateHelp: string;
  staged?: string;
  setup: boolean;
  chips?: UsageChip[];
  chipsTitle: string;
  chipsTooltip: string;
}

export interface UsageDetails {
  title: string;
  refreshing: boolean;
  refreshLabel: string;
  refreshTooltip: string;
  cards: {
    provider: string;
    name: string;
    title: string;
    beta: boolean;
    account?: string;
    windows: { label: string; used: string; fraction: number; reset?: string; forecast?: { text: string; warning: boolean }; warning: boolean }[];
    detail?: string;
    note?: string;
    checkedAt?: string;
    reset?: { title: string; rows: { program: string; label: string; text: string }[]; link: string; url: string };
  }[];
  direct?: { label: string; description: string; on: boolean };
  shared: string;
}

export interface DashboardModel {
  subtitle: string;
  running: number;
  waiting: number;
  done: number;
  usage?: { provider: string; name: string; bars: { label: string; percent: string; fraction: number; warning: boolean }[] }[];
  workspaces: { id: string; name: string; path: string; local: boolean; git?: GitInfo; rows: string[] }[];
  /** MC-26: "나를 기다리는 창 n개" while a pane waits; a click goes there. */
  attention?: string | null;
  /** MC-585: the steps of each pane under way, by pane id. */
  steps?: Record<string, { text: string; tone: Tone }[]>;
  /** MC-585: the agent panes whose run ended today, the newest first. */
  ended?: { id: string; at: number; age: string; result?: string }[];
}

/** MC-59: a row of the sidebar's 봇 group: the bot's pane, its name, and its workspace (none for an independent bot, which works in
 * `folder`). */
export interface SidebarBot {
  id: string;
  handle: string;
  workspace?: string;
  /** The workspace it works in (none for an independent bot): a double click selects it. */
  workspaceId?: string;
  folder?: string;
  /** MC-64: it sleeps: its schedules and triggers skip and others' requests are refused. */
  asleep?: boolean;
  /** MC-64: how many schedules and triggers are sent to it, and the soonest next fire (RFC 3339). */
  jobs?: number;
  nextRun?: string;
  /** MC-183: the schedule that next run is (named in the row's one sentence). */
  nextJob?: string;
  /** MC-176: the cron/rrule of the next scheduled job, formatted in plain words in the sidebar. */
  nextWhen?: string;
  /** MC-68: it carries instructions of its own (a bot at work, listed in the 봇 tab). */
  instructed?: boolean;
  /** MC-73: its last report. */
  report?: SidebarReport;
  /** MC-108: what an independent bot watches: the workspace whose folder it works in, the workspaces its jobs live in, the GitHub
   *  repositories they name. */
  watches?: BotWatch[];
}

/** MC-108: a workspace or a GitHub repository an independent bot watches. */
export interface BotWatch {
  kind: 'workspace' | 'repo';
  /** The workspace's name, or the repository's `owner/name`. */
  label: string;
  workspaceId?: string;
}

/** MC-73: a bot's last report as its row shows it. */
export interface SidebarReport {
  id: string;
  status: 'ok' | 'report' | 'needs' | 'failed';
  summary: string;
  at: string;
  unread: boolean;
}

export interface ShellModel {
  version: string;
  dialogOpen: boolean;
  dashboard?: DashboardModel;
  panes: PaneInfo[];
  entry: Counts;
  workspaces: SidebarWorkspace[];
  /** MC-59: the sidebar's 봇 group: every bot, the independent ones first. */
  bots?: SidebarBot[];
  /** MC-73: how many bot reports wait unread (the report box's count). */
  botReportsUnread?: number;
  /** MC-90: the 알림 함's unread general notices (a workspace run that finished). */
  noticesUnread?: number;
  /** MC-97: moves whenever the 알림 함's 이벤트 (the event inbox) changes, so the open tab reads it again. */
  eventInboxVersion?: number;
  /** MC-99: how many trigger actions wait for the person's approval. */
  automationApprovals?: number;
  /** MC-144: 모두 멈춤 is on: nothing starts on its own. */
  automationPaused?: boolean;
  /** The servers whose workspaces the sidebar lists under this PC's own. */
  servers?: RemoteServer[];
  header?: HeaderModel;
  layout?: LayoutModel;
  error?: string;
  resource?: string;
  /** GitHub #101: the resource banner's button, which opens the disk cleanup window. */
  resourceAction?: string;
  countdown?: string;
  status: StatusModel;
  usage?: UsageDetails;
  setupNeeded: boolean;
  /** The status bar's pet paw and agent status capsule (MainWindow.CompanionControls.cs). */
  companion?: { petOn: boolean; petLabel: string; petHelp?: string | null; busy: boolean; count?: string | null; statusLabel: string } | null;
}

export interface AddMenuEntry {
  entry: string;
  label: string;
  provider?: string;
  shortcut?: string;
}

export interface AddMenu {
  workspaceId?: string;
  entries: AddMenuEntry[];
  disabled: boolean;
}

/** A dialog one of the window's flows asked the page to draw; the page answers it with `dialogAnswer`. */
export type DialogRequest =
  | { type: 'confirm'; title: string; message: string; primary?: string; close: string; defaultPrimary: boolean; destructive?: boolean }
  | { type: 'rename'; title: string; hint: string; current: string; field: string; save: string; cancel: string; automatic?: string }
  | { type: 'resumeChoice'; provider: string; title: string; message: string; checking: boolean }
  | { type: 'resumeList'; provider: string; title: string; path: string }
  | { type: 'conversationSearch'; title: string; path: string }
  | { type: 'newFolder'; title: string; subtitle: string; labels: CreateLabels; location: string }
  | { type: 'gitCreate'; title: string; subtitle: string; labels: CreateLabels; location: string }
  | { type: 'paneWorktreeChoice'; title: string; message: string; canWorktree: boolean; worktree: string; always: string; sameFolder: string; cancel: string }
  | { type: 'paneWorktreeText'; title: string; message: string; current: string; placeholder: string; save: string; cancel: string }
  | { type: 'paneWorktreeChanges'; title: string; paneId: string; files: { path: string; status: string }[]; none: string; pick: string }
  | { type: 'paneWorktreeList'; title: string; empty: string; close: string; rows: WorktreeListRow[] }
  | { type: 'paneFork'; title: string; message: string; carry: string; canCarry: boolean; noChanges: string; fork: string; cancel: string }
  | { type: 'diskCleanup'; title: string };

/** One row of a workspace's worktree list (MainWindow.PaneWorktree.cs ShowWorktreeList). */
export interface WorktreeListRow {
  id: string;
  title: string;
  branch: string;
  path: string;
  origin: 'open' | 'kept' | 'found';
  originText: string;
  counts: string;
  actions: { action: string; label: string }[];
}

/**
 * The create sheets' words (MainWindow.WorkspaceCreate.cs WorkspaceCreateLabels), each from its locale key: `path` keeps its
 * `{path}`. The name, location and Git errors and the clone's progress come worded from the host's calls and pushes.
 */
export interface CreateLabels {
  name: string;
  location: string;
  choose: string;
  path: string;
  gitInit: string;
  create: string;
  cancel: string;
  url: string;
  urlPlaceholder: string;
  test: string;
  checking: string;
  reachable: string;
  openSetup: string;
  starting: string;
}

export interface OpenDialog {
  id: number;
  dialog: DialogRequest;
}

export interface ResumeRow {
  id: string;
  provider: string;
  title: string;
  untitled: boolean;
  beta: boolean;
  details: string;
  busy: boolean;
  help: string;
}

export interface ResumeRows {
  rows: ResumeRow[];
  hidden?: string;
  empty?: string;
  reason?: string;
}

/** One session 대화 검색 found (conversation_search.rs `row`): `id` is `provider:session`. */
export interface ConversationHit {
  id: string;
  provider: string;
  agent: string;
  title: string;
  date: string;
  snippet: string;
  matches: string;
}

/** `conversationSearch{query}`: the sessions searched and, for a query with words, what matched (newest first). */
export interface ConversationResults {
  count: number;
  hits: ConversationHit[];
}

/** host → web pushes of the frame. */
export type ShellPush =
  | { kind: 'shell'; shell: ShellModel }
  | { kind: 'dialog'; id: number; dialog: DialogRequest }
  | { kind: 'dialogClose'; id: number }
  | { kind: 'dialogUpdate'; id: number; checking: boolean }
  | { kind: 'select'; paneId: string; loopId?: string; connectionId?: string; result?: { path: string; workspaceId: string; origin: string } }
  /** A running clone's progress in a 'Git으로 생성' sheet (`id` is the dialog's), worded by the host in `text`. */
  | { kind: 'gitProgress'; id: number; phase: string; percent: number; fraction: number; text: string };
