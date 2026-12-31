// MC-119: the loop data contract (docs/loops-contract.md), JSON camelCase as the Rust host sends and receives it.

export type LoopState = 'draft' | 'running' | 'paused' | 'passed' | 'failed' | 'stopped';
export type LoopPhase = 'prepare' | 'build' | 'verify' | 'repair' | 'judge' | 'improve' | 'done';
export type CriterionLevel = 'L0' | 'L1' | 'L2' | 'L3' | 'L4' | 'L5';
export type CriterionStatus = 'pending' | 'passed' | 'failed';
export type IterationOutcome = 'running' | 'passed' | 'failed' | 'stopped';
export type LoopStopReason =
  | 'passed'
  | 'maxIterations'
  | 'maxMinutes'
  | 'maxCost'
  | 'budget'
  | 'sameFailure'
  | 'person'
  | 'repairEnded'
  | 'paneClosed'
  | 'criterionUnrunnable'
  | 'prepareFailed'
  | (string & {});

/** MC-274: what a failed check's own words say went wrong. */
export type LoopStopCause =
  | 'commandNotFound'
  | 'couldNotStart'
  | 'noPackageJson'
  | 'missingScript'
  | 'noCargoToml'
  | 'noGoMod'
  | 'timedOut'
  | 'failed'
  | (string & {});

/** MC-274: one criterion a stop is about (its output tail is masked; the phone gets none). */
export interface LoopStopCriterion {
  id: string;
  title: string;
  command?: string | null;
  cwd?: string | null;
  exitCode?: number | null;
  timedOut?: boolean;
  cause: LoopStopCause;
  /** The line that says what went wrong. */
  said?: string;
  /** The last lines of its output. */
  output?: string;
}

/** MC-274: why a loop ended other than passed. Absent on records from before it. */
export interface LoopStopDetail {
  reason: LoopStopReason;
  phase: 'prepare' | 'baseline' | 'iteration' | 'improve' | 'judge' | (string & {});
  iteration?: number | null;
  criteria?: LoopStopCriterion[];
  /** prepareFailed: the setup command. */
  command?: string | null;
  /** What went wrong in words (masked). */
  message?: string | null;
  /** prepareFailed: the end of the setup command's output (masked). */
  output?: string;
  /** MC-527: sameFailure: the earlier turn whose failure came back after others in between. */
  returnedRound?: number | null;
}

export interface CriterionCheck {
  kind: 'command' | 'verifyConfig' | 'checklist' | (string & {});
  name?: string;
  command?: string | null;
  cwd?: string | null;
}

export interface CriterionEvidence {
  level: string;
  summary: string;
  at?: string | null;
  durationMs?: number | null;
}

export interface Criterion {
  id: string;
  text: string;
  check: CriterionCheck;
  level: CriterionLevel | (string & {});
  status: CriterionStatus;
  evidence?: CriterionEvidence | null;
}

export interface LoopLimits {
  maxIterations: number;
  maxMinutes: number;
  maxCostUsd: number;
}

export interface LoopIteration {
  n: number;
  kind: 'build' | 'repair' | (string & {});
  runId?: string | null;
  startedAt?: string | null;
  finishedAt?: string | null;
  outcome: IterationOutcome;
  failed: string[];
  changedFiles: number;
  added: number;
  removed: number;
  costUsd: number;
  /** MC-132: criteria that failed once this round and passed when run again (flaky). */
  flaky?: string[];
}

export interface LoopGuard {
  protectedFiles: number;
  touched: string[];
  testsAtStart: number;
  testsNow: number;
  skipsAdded: number;
  flags: string[];
  /** The guard could not run (an SSH workspace): nothing is locked, the checks still decide. */
  unavailable?: boolean;
  /** MC-128: why: "ssh", or "noGit" (git could not list the folder). */
  unavailableReason?: string;
}

export type LoopLens = 'security' | 'correctness' | 'performance' | 'ux';

/** MC-137: what to improve once the criteria pass: each lens once a round. */
export interface LoopImprove {
  lenses: LoopLens[];
  rounds: number;
}

/** MC-137: one improvement of the loop's ledger. */
export interface LoopImprovement {
  round: number;
  lens: LoopLens | (string & {});
  runId?: string | null;
  startedAt: string;
  finishedAt?: string | null;
  outcome: 'running' | 'kept' | 'reverted' | 'nothing' | 'unfinished' | (string & {});
  changedFiles: number;
  added: number;
  removed: number;
  costUsd: number;
  /** Criteria that failed with it, so it was taken back. */
  failed?: string[];
  /** The guard's flags raised with it. */
  flags?: string[];
  /** MC-573: the accepted proposal it carries out (absent: the agent looked from `lens` by itself). */
  proposal?: string | null;
}

/** MC-573: another program's feature a proposal learned from. */
export interface LoopProposalSource {
  name: string;
  url?: string | null;
  lesson: string;
}

/** MC-573: one better way the evaluating agent sees, for the person to take or leave. */
export interface LoopProposal {
  id: string;
  /** Before the work began, or after a pass (then `round` counts the rounds of improvement). */
  stage: 'direction' | 'improve' | (string & {});
  round: number;
  at: string;
  title: string;
  why: string;
  change: string;
  /** Other ways it weighed, and why not those. */
  others?: string[];
  sources?: LoopProposalSource[];
  status: 'waiting' | 'accepted' | 'declined' | (string & {});
  /** Accepted because the loop accepts every one by itself. */
  auto?: boolean;
  decidedAt?: string | null;
}

/** MC-573: one look for proposals and what came of it. */
export interface LoopProposalAsk {
  stage: 'direction' | 'improve' | (string & {});
  round: number;
  at: string;
  outcome: 'found' | 'nothing' | 'unavailable' | (string & {});
  reason?: string | null;
  agent?: string | null;
  model?: string | null;
  sameAgent?: boolean;
  costUsd?: number;
}

/** MC-573: a loop's proposals (absent: it looks for none). */
export interface LoopProposals {
  /** Every proposal of this loop is accepted without asking. */
  autoAccept?: boolean;
  items?: LoopProposal[];
  asks?: LoopProposalAsk[];
}

/** MC-138: what another agent said about the goal. */
export interface LoopJudgement {
  at: string;
  verdict: 'met' | 'notMet' | 'unavailable' | 'withheld' | (string & {});
  reason: string;
  agent?: string | null;
  model?: string | null;
  /** The agent that did the work, in a conversation of its own: no other one was there to ask. */
  sameAgent?: boolean;
  costUsd: number;
}

/** MC-141: one check of the round under way. */
export interface LoopCheckProgress {
  id: string;
  state: 'waiting' | 'running' | 'passed' | 'failed' | (string & {});
  startedAt?: string;
  durationMs?: number;
  summary?: string;
  /** The running command's last whole line. */
  line?: string;
}

/** MC-141: what a running loop does now (only while the app drives it; never kept). */
export interface LoopProgress {
  step: 'prepare' | 'baseline' | 'build' | 'repair' | 'improve' | 'check' | 'recheck' | 'judge' | 'propose' | (string & {});
  since: string;
  agent?: string;
  checks?: LoopCheckProgress[];
}

/** MC-230: a run interrupted by a usage limit (switched in-place or paused), preserved for run history & cost parity. */
export interface LoopLimitRun {
  runId?: string | null;
  kind: string;
  lens?: LoopLens | null;
  startedAt: string;
  finishedAt?: string | null;
  changedFiles: number;
  added: number;
  removed: number;
  costUsd: number;
  resetsAt?: string | null;
  inTurn?: boolean;
}

/** A peer agent status message / coordination note delivered to a loop without interrupting it. */
export interface LoopAgentNote {
  id: string;
  from: string;
  fromPaneId?: string | null;
  text: string;
  at: string;
  delivered?: boolean;
}

export interface LoopRecord {
  id: string;
  paneId: string;
  workspaceId: string;
  title: string;
  goal: string;
  state: LoopState;
  phase: LoopPhase | (string & {});
  criteria: Criterion[];
  criteriaHash?: string | null;
  limits: LoopLimits;
  iterations: LoopIteration[];
  guard: LoopGuard;
  costUsd: number;
  startedAt: string;
  finishedAt?: string | null;
  stopReason?: LoopStopReason | null;
  /** MC-274: why it ended, in detail (the criteria, commands and output involved). */
  stopDetail?: LoopStopDetail | null;
  baseCommit?: string | null;
  /** The person asked to pause; the loop stops after its current turn and checks. */
  pausing?: boolean;
  /** Minutes the loop has been driven, paused time left out (the page warns past limits.maxMinutes; MC-150: never a stop). */
  activeMinutes?: number;
  /** MC-149: when activeMinutes was counted (a running loop has run on since). */
  activeAt?: string | null;
  /** MC-128: the criteria before the goal turn (ids that passed and failed already). */
  baseline?: { at: string; passed: string[]; failed: string[] } | null;
  /** MC-128: every deciding criterion already passed at the start, so a pass also needs a new test. */
  requireNewTest?: boolean;
  /** Why the loop paused by itself; cleared when it goes on. MC-132 "checkTimedOut": a check outran its time twice. MC-137
   *  "restoreFailed": an improvement could not be taken back. MC-138 "judgeRejected": the judge said no three times in a row.
   *  MC-139 "filesChanged": the files kept changing while they were judged. MC-218 "judgeWithheld": the work could not be
   *  handed to the judge (an SSH folder too large). MC-489 "accountSwitch": Claude stopped before going on with a conversation
   *  another sign-in began, and the pane's card waits for the person's choice. MC-573 "proposal": a proposal waits for the person.
   *  MC-604 "repoConfig": the agent was not started, as the folder's hooks, servers and plugins were not allowed. */
  pauseReason?: string | null;
  /** MC-135: the handle of the bot the loop made for itself (its pane is `paneId`, in its own worktree). */
  bot?: string | null;
  /** MC-137: what to improve after a pass, what came of it, and why it ended. */
  improve?: LoopImprove | null;
  improvements?: LoopImprovement[];
  improveEnd?: string | null;
  /** MC-138: who judges the goal ("auto" or an agent; absent: nobody) and what was said, oldest first. */
  judge?: string | null;
  judgements?: LoopJudgement[];
  /** MC-573: the better ways another agent proposed, and what the person said to each. */
  proposals?: LoopProposals | null;
  /** MC-295: the person's rubric the judge reads with the goal, fixed at the start. */
  rubric?: string | null;
  /** MC-145: the commit the bot's branch was merged as. */
  mergedCommit?: string | null;
  /** Target branch the bot's branch was merged into (kept after the bot pane/worktree is cleaned up). */
  mergedBaseBranch?: string | null;
  /** MC-248: the merge as a step of the loop: a conflict goes to the bot, the criteria are checked again, then it is merged. */
  mergeStep?: LoopMergeStep | null;
  /** MC-456: the rounds one run gets, set once a loop out of rounds is run again (다시 돌리기). */
  roundBudget?: number | null;
  /** MC-249: when the person completed it (루프 완료): its bot and pane are gone; it stays in the 완료 group until deleted. */
  completedAt?: string | null;
  /** MC-468: the merge's tidy-up (the bot pane and worktree) runs now: 루프 완료 waits for it. Set by the host, never stored. */
  cleaning?: boolean;
  /** MC-468: 루프 완료 was pressed and the host is still on it (waiting for the tidy-up, or asking). Set by the host, never stored. */
  completing?: boolean;
  /** MC-345: each build, repair and improvement turn starts a new provider conversation. */
  freshContext?: boolean;
  /** MC-227: usage-limit agent continuation setting: null/undefined (off), 'auto', or a provider id. */
  usageLimitFallback?: string | null;
  /** MC-227: sanitized quota reset time shown when paused for 'usageLimit'. */
  limitResetsAt?: string | null;
  /** MC-227: previous agent when this loop switched agents in-place after hitting a usage limit. */
  switchedFromProvider?: string | null;
  /** MC-230: runs interrupted by a usage limit, kept so run history and costs reconcile. */
  limitRuns?: LoopLimitRun[];
  /** Peer agent status updates / messages sent to this loop without interrupting it. */
  agentNotes?: LoopAgentNote[];
  /** MC-141: what it does now. */
  progress?: LoopProgress | null;
  /** MC-526: what this loop taught, waiting for the person (only on the computer the loop ran on). */
  nextLoopPoint?: NextLoopPoint | null;
  /** MC-526: the saved points it was given at its start, as they read then. */
  usedPoints?: { id: string; text: string }[];
  /** MC-293: a loop of a connected computer (it runs there; this computer only watches and steers it). */
  remote?: { connectionId: string; hostName: string } | null;
  /** MC-293: the mirrored pane here of a remote loop's bot pane, when this computer shows it. */
  remotePaneId?: string | null;
}

/** MC-293: one connected computer's loops in the loops tab (`remoteLoopList`, the `remoteLoops` push). */
export interface RemoteLoopGroup {
  connectionId: string;
  hostName: string;
  /** The mirror reads that computer now; otherwise the loops are as last seen and nothing can be done to them. */
  live: boolean;
  /** That computer's Loops switch. */
  enabled: boolean;
  /** Why its loops could not be read (no full access there, …). */
  error?: string | null;
  /** It had more loops than one answer carries (the newest are shown). */
  cut?: boolean;
  loops: LoopRecord[];
}

/** host → web: the connected computers' loops moved (MC-293). */
export interface RemoteLoopsMessage {
  kind: 'remoteLoops';
  groups: RemoteLoopGroup[];
}

export interface LoopListAnswer {
  enabled: boolean;
  loops: LoopRecord[];
  /** MC-239: the host's push revision this whole list is at. */
  rev?: number;
}

/** host → web: pushed whenever a loop record or the enabled switch changes. */
export interface LoopsMessage {
  kind: 'loops';
  enabled?: boolean;
  /** MC-239: the records that changed (`delta`), else the whole list. */
  loops: LoopRecord[];
  /** MC-239: set when `loops` holds only the changed records; `order` is every record's id, newest first. */
  delta?: boolean;
  order?: string[];
  rev?: number;
}

export interface LoopsState {
  enabled: boolean;
  loops: readonly LoopRecord[];
  /** MC-239: the last push revision applied; a delta applies only on top of the one before it. */
  rev?: number;
  /** MC-239: a delta did not follow the last one: the page must read the whole list again (`loopList`). */
  needsResync?: boolean;
  /** The newest delta revision dropped for a gap: a whole list older than it (an answer that crossed that push) leaves
   *  `needsResync` set, so the list is read again. */
  aheadRev?: number;
}

export interface LoopStartArgs {
  paneId: string;
  goal: string;
  criteria: Criterion[];
  limits: LoopLimits;
}

/** MC-135: `loopStart` in a workspace: the host makes the loop's own bot (`agent`, `model`) there, in its own worktree. */
export interface WorkspaceLoopStartArgs {
  workspaceId: string;
  agent: string;
  model?: string;
  goal: string;
  criteria: Criterion[];
  limits: LoopLimits;
  /** MC-137, MC-138: what happens after the criteria pass (null and 'off': nothing). */
  improve: LoopImprove | null;
  judge: string;
  /** MC-573: whether the loop looks for better ways to propose, and accepts them by itself; omitted when off. */
  propose?: 'ask' | 'auto';
  /** MC-295: the person's rubric for the judge, omitted when empty or when nobody judges. */
  rubric?: string;
  /** MC-345: start each turn in a new provider conversation, omitted when off. */
  freshContext?: boolean;
  /** MC-526: false gives this loop none of the project's saved points; omitted when they go along. */
  usePoints?: false;
  /** MC-227: usage-limit continuation target ('auto' or provider id), omitted when off. */
  usageLimitFallback?: string;
}

/** MC-248: where the loop's merge is: the bot resolves a conflict, the criteria are checked again, the bot repairs, then it is merged (or it is stuck). */
export type LoopMergeStage = 'resolving' | 'checking' | 'repairing' | 'merging' | 'stuck';

export interface LoopMergeStep {
  stage: LoopMergeStage;
  attempt: number;
  startedAt: string;
  at?: string | null;
  /** Why it is stuck (sanitized host words, or 'appClosed'). */
  note?: string | null;
  /** Criteria that failed when checked again after the bot's resolve. */
  failed?: string[];
}

/** MC-526: one thing that happened in a loop, which its point is based on. */
export interface LoopPointFact {
  kind: 'criterion' | 'judge' | 'improvement';
  /** The turn, or the number of the judgement or improvement. */
  n: number;
  criterion?: string | null;
  /** The criterion's title, the judge's reason or the improvement's point of view. */
  text: string;
  times: number;
}

export interface NextLoopPoint {
  at: string;
  state: 'nothing' | 'proposed' | 'saved' | 'dropped';
  situation?: string;
  action?: string;
  evidence?: LoopPointFact[];
  agent?: string | null;
}

/** A saved point of a project: `on` is the person's switch, `given` whether the next loop gets it (the newest `most` do). */
export interface SavedLoopPoint {
  id: string;
  text: string;
  on: boolean;
  given: boolean;
}

export interface LoopPointTally {
  loops: number;
  repairs: number;
  rejections: number;
}

/** What `loopPoints`, `loopPointSet` and `loopPointDelete` answer. */
export interface LoopPointsAnswer {
  points: SavedLoopPoint[];
  most: number;
  comparison: { with: LoopPointTally; without: LoopPointTally };
}
