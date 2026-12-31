// What the host pushes of the cards above a pane's composer and its status line (MainWindow.WebShell.Cards.cs, records
// Web*Card): read from the never-shown WinUI pane view, so which card shows and every rule behind it stays C#'s. Words the
// host already put together (titles with counts, C# string constants) come as text; fixed labels are locale keys here.

export interface NextActionsCard {
  kind: 'nextActions';
  entryId: string;
  actions: string[];
}

export interface PlanRecord {
  id: string;
  outcomeTitle: string;
  tone: 'done' | 'wait' | 'stop';
  time: string;
  /** "Received 10:05": the expanded document's subtitle (PlanCardSupport.receivedText). */
  received: string;
  headline: string;
  plan: string;
  truncated: boolean;
  feedback?: string;
}

export interface PlanHistoryCard {
  kind: 'planHistory';
  /** Newest first. */
  records: PlanRecord[];
}

export interface BackgroundTask {
  text: string;
  status: string;
  /** Kind · status · elapsed · notice, as the WinUI row says it: a background sub-agent's or run's kind words when the row meets its block. */
  detail: string;
  /** A background run's last output line, for a dim monospace line under the row; absent otherwise. */
  tail?: string;
  /** The CLI's task id: the row's key for opening it. */
  id?: string;
  /** Opened: the command a run runs, or a sub-agent's first prompt line; absent without a block to read it from. */
  command?: string;
  /** Opened: a run's last output lines (at most six). */
  tailLines?: string[];
}

export interface BackgroundCard {
  kind: 'background';
  /** The header's counts, how many tasks ended and how many still run, already joined (Core PlanCardSupport.BackgroundCounts). */
  counts: string;
  open: boolean;
  tasks: BackgroundTask[];
}

export interface PermissionField {
  label: string;
  value: string;
  code: boolean;
}

export interface PermissionCard {
  kind: 'permission';
  requestId: string;
  title: string;
  tool: string;
  waiting?: string;
  headline?: string;
  fields: PermissionField[];
  summary?: string;
  path?: string;
  reason?: string;
  cannotAllow?: string;
  canAllow: boolean;
  inputJson: string;
  rawJson: string;
  onceOnly: string;
  deny: string;
  allowOnce: string;
  /** MC-34: the sandbox's network card also offers 항상 (the host is added to the workspace's allow list). */
  allowAlways?: string;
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

export interface QuestionnaireCard {
  allowPartial?: boolean;
  kind: 'questionnaire';
  requestId: string;
  count: number;
  questions: Question[];
}

export interface PlanCard {
  kind: 'plan';
  requestId: string;
  count: number;
  received: string;
  plan: string;
  /** The diagram draws the plan; only the answers show here. */
  actionsOnly: boolean;
  sending: boolean;
  error?: string;
}

export interface AntigravityAction {
  heading: string;
  target?: string;
  code: boolean;
  rule?: string;
  onceOnly?: string;
}

export interface AntigravityCard {
  kind: 'antigravity';
  cardId: string;
  runId: string;
  actions: AntigravityAction[];
  reason?: string;
  busy: boolean;
  canAllow: boolean;
  canAllowAlways: boolean;
  alwaysTip?: string;
}

export type TerminalPromptInput = 'yesNo' | 'secret' | 'text' | 'choice';

/** A command in the pane's terminal waiting for input (MainWindow.TerminalPrompts.cs). */
export interface TerminalPromptCard {
  kind: 'terminalPrompt';
  promptId: string;
  text: string;
  options: string[];
  input: TerminalPromptInput;
  defaultYes?: boolean;
}

export interface LoginLine {
  text: string;
  tone: 'ink2' | 'wait';
  busy: boolean;
}

export type LoginButton = 'login' | 'cancel' | 'terminal' | 'resend';

export interface LoginCard {
  kind: 'login';
  title: string;
  lines: LoginLine[];
  url?: string;
  asksForCode: boolean;
  buttons: LoginButton[];
  loginEnabled: boolean;
}

export interface StatusSegment {
  text: string;
  /** The terminal's colour as #rrggbb, or none: then `ink` names the token. */
  color?: string;
  ink?: 'ink' | 'ink2';
  dim: boolean;
  bold: boolean;
  italic: boolean;
  underline: boolean;
}

export interface StatusTrust {
  prompt: string;
  command: string;
  allow: string;
  deny: string;
  note: string;
}

export interface StatusLineCard {
  kind: 'statusLine';
  lines: StatusSegment[][];
  error?: string;
  trust?: StatusTrust;
  tip: string;
  label: string;
}

/** MC-426: Claude Code stopped before a conversation another sign-in began went on; the buttons send `accountSwitchAction`. */
export interface AccountSwitchCard {
  kind: 'accountSwitch';
  title: string;
  lines: string[];
  note?: string;
}

export type RepoConfigKind = 'hook' | 'server' | 'helper' | 'env' | 'plugin' | 'marketplace' | 'skill' | 'rules' | 'setting' | 'unreadable';

/** One thing a folder makes an agent run by itself; `hidden` names what has a value the card holds back. */
export interface RepoConfigItem {
  kind: RepoConfigKind;
  name: string;
  detail: string;
  hidden: string[];
}

export interface RepoConfigSource {
  path: string;
  allowed: boolean;
  items: RepoConfigItem[];
}

/** MC-592: a run waits for a yes to what its folder runs by itself; the buttons send `repoConfigAnswer`. */
export interface RepoConfigCard {
  kind: 'repoConfig';
  id: string;
  /** The agent that would run it: its id, and its name. */
  provider: string;
  agent: string;
  /** The SSH machine it would run on; null: this computer. */
  host: string | null;
  folder: string;
  changed: boolean;
  canAllow: boolean;
  /** MC-604: false when its agent cannot run without them, so a no is that the run does not start. */
  canLeaveOut: boolean;
  sources: RepoConfigSource[];
}

export type Card =
  | NextActionsCard
  | PlanHistoryCard
  | BackgroundCard
  | PermissionCard
  | QuestionnaireCard
  | PlanCard
  | AntigravityCard
  | TerminalPromptCard
  | LoginCard
  | StatusLineCard
  | AccountSwitchCard
  | RepoConfigCard;
