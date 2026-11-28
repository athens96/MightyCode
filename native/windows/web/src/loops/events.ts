// MC-119: window events that open/close the loop detail view and the loop create sheet.
import { switchSidebarTab } from '../shell/botTab';

export const openLoopDetailEvent = 'mighty:open-loop-detail';
export const closeLoopDetailEvent = 'mighty:close-loop-detail';
export const openLoopCreateEvent = 'mighty:open-loop-create';

export interface OpenLoopCreateDetail {
  /** The pane it was opened from (its composer): its workspace and agent come first, and a started loop clears its text. */
  paneId?: string;
  /** MC-135: the workspace to start in (the loop makes its own bot there, in its own worktree). */
  workspaceId?: string;
  goal?: string;
  /** Opened from the pane's composer with its text as the goal: a started loop then clears that text (and only then). */
  fromComposer?: boolean;
}

/** Shows a loop's detail view in the main area (optionally switching the sidebar to the 루프 tab). */
export function openLoopDetail(loopId: string, focusTab = false) {
  if (focusTab) switchSidebarTab('loops');
  window.dispatchEvent(new CustomEvent<string>(openLoopDetailEvent, { detail: loopId }));
}

/** Returns the main area from the loop detail view back to the workspace panes/dashboard. */
export function closeLoopDetail() {
  window.dispatchEvent(new Event(closeLoopDetailEvent));
}

/** Opens the loop create sheet from a pane, prefilled with `goal` (the composer's text when `fromComposer`): the pane's workspace
 *  and agent are chosen first (MC-135: the loop still makes its own bot there). */
export function openLoopCreate(paneId: string, goal = '', fromComposer = false) {
  window.dispatchEvent(new CustomEvent<OpenLoopCreateDetail>(openLoopCreateEvent, { detail: { paneId, goal, fromComposer } }));
}

/** MC-135: opens the loop create sheet for a workspace (none: the active one). */
export function openLoopCreateIn(workspaceId?: string) {
  window.dispatchEvent(new CustomEvent<OpenLoopCreateDetail>(openLoopCreateEvent, { detail: { workspaceId, goal: '', fromComposer: false } }));
}
