// The bar over an agent pane that works in its own worktree (the Mac's PaneWorktreeBar, docs/devtool-features.md §12): what it
// says and which actions it offers, from the pane's record and the status the host reads with git (paneWorktreeStatus).
import type { PaneWorktree } from '../store/models';
import { portBlockLabel } from '../tasks/taskRunnerModel';

/** A run action running in the worktree (MC-25). */
export interface WorktreeAction {
  name: string;
  url?: string | null;
  runId?: string;
}

export interface WorktreeStatus {
  ahead: number;
  behind: number;
  changed: number;
  known: boolean;
  busy: boolean;
  conflict: boolean;
  canUndo: boolean;
  actions?: WorktreeAction[];
  /** MC-47: the worktree is on an SSH machine (nothing here to show in the file manager or open in a local editor). */
  remote?: boolean;
  /** MC-52: the editor that opens it over there by its Remote-SSH address (VS Code, Cursor), when the setting names one. */
  remoteEditor?: string | null;
}

export interface BarAction {
  action: string;
  label: string;
  help?: string;
}

export interface WorktreeBarModel {
  branch: string;
  help: string;
  ahead?: { text: string; help: string };
  behind?: { text: string; help: string };
  changed?: { text: string; help: string };
  port: { text: string; help: string };
  /** The worktree's port block (`:41010–41019`), when one is assigned. */
  portBlock?: { text: string; help: string };
  /** Run actions running in it, each with its address when one was found. */
  actions: { name: string; url: string | null; help: string }[];
  setup?: { tone: 'run' | 'done' | 'err'; text: string };
  /** Merge, or Commit and merge; none while there is nothing to merge (MC-153). */
  primary?: BarAction;
  resolve?: BarAction;
  menu: BarAction[];
}

type Translate = (key: string, vars?: Record<string, string | number>) => string;

/**
 * MC-153: whether the worktree has something to merge. A merged one (from here or with git) and one nothing was done in have neither
 * commits ahead nor files changed. False until the host read it, so a merged pane's bar does not show the button first; true when git
 * could not tell.
 */
export function hasToMerge(status: WorktreeStatus | null): boolean {
  return status !== null && (!status.known || status.ahead > 0 || status.changed > 0);
}

/** The bar's words and actions: Merge, or Commit and merge while files are changed; Ask to resolve after a conflict. */
export function worktreeBar(pane: PaneWorktree, status: WorktreeStatus | null, t: Translate): WorktreeBarModel {
  const base = pane.baseBranch;
  const changed = status?.changed ?? 0;
  const model: WorktreeBarModel = {
    branch: t('paneWorktree.bar.branch', { branch: pane.branch, base }),
    help: pane.workingFolder ?? pane.worktreePath,
    port: { text: 'PORT ' + pane.port, help: t('paneWorktree.bar.portHelp', { port: pane.port }) },
    primary: !hasToMerge(status) ? undefined : changed > 0
      ? { action: 'commitMerge', label: t('paneWorktree.bar.commitMerge'), help: t('paneWorktree.bar.commitMergeHelp', { base }) }
      : { action: 'merge', label: t('paneWorktree.bar.merge'), help: t('paneWorktree.bar.mergeHelp', { base }) },
    menu: [
      { action: 'changes', label: t('paneWorktree.bar.changes') },
      { action: 'terminal', label: t('paneWorktree.bar.terminal') },
      // An SSH pane's worktree is on its machine (MC-52): shown in the app's files pane over ssh, and opened in VS Code or Cursor
      // by its Remote-SSH address when the setting names one (else the host opens the files pane and says why).
      ...(status?.remote ? [
        { action: 'files', label: t('ssh.worktree.showFiles') },
        { action: 'editor', label: status.remoteEditor ? t('ssh.worktree.openRemote', { editor: status.remoteEditor }) : t('editor.openFolder') },
      ] : [
        { action: 'reveal', label: t('menu.showInExplorer') },
        // 편집기에서 열기: the folder the pane's runs work in (src-tauri editor.rs).
        { action: 'editor', label: t('editor.openFolder') },
      ]),
      { action: 'port', label: t('paneWorktree.bar.openPort', { port: pane.port }) },
    ],
    actions: (status?.actions ?? []).map((action) => {
      const url = action.url && /^https?:\/\//i.test(action.url) ? action.url : null;
      return { name: action.name, url, help: url ? t('paneWorktree.bar.actionAt', { name: action.name, url }) : t('paneWorktree.bar.actionRunning', { name: action.name }) };
    }),
  };
  const block = portBlockLabel(pane.portBase ?? 0, pane.portCount ?? 0);
  if (block) {
    model.portBlock = { text: block, help: t('paneWorktree.bar.portBlockHelp', { range: block, port: pane.portBase ?? 0, count: pane.portCount ?? 0 }) };
  }
  if (status?.known) {
    model.ahead = { text: '↑' + status.ahead, help: t('paneWorktree.bar.ahead', { count: status.ahead, base }) };
    if (status.behind > 0) model.behind = { text: '↓' + status.behind, help: t('paneWorktree.bar.behind', { count: status.behind, base }) };
    if (status.changed > 0) model.changed = { text: '±' + status.changed, help: t('paneWorktree.bar.changed', { count: status.changed }) };
  }
  if (pane.setupStatus === 'running') model.setup = { tone: 'run', text: t('paneWorktree.bar.setupRunning') };
  else if (pane.setupStatus === 'done') model.setup = { tone: 'done', text: t('paneWorktree.bar.setupDone') };
  else if (pane.setupStatus === 'failed') model.setup = { tone: 'err', text: t('paneWorktree.bar.setupFailed') };
  if (status?.conflict && hasToMerge(status)) model.resolve = { action: 'resolve', label: t('paneWorktree.bar.resolve'), help: t('paneWorktree.bar.resolveHelp', { base }) };
  if (status?.canUndo) model.menu.push({ action: 'undo', label: t('paneWorktree.bar.undo', { base }) });
  model.menu.push({ action: 'pr', label: t('paneWorktree.bar.pr') }, { action: 'discard', label: t('paneWorktree.bar.discard') });
  return model;
}

/**
 * The line of the file as it is now that each line of a unified diff stands at (편집기에서 열기 from the changes sheet): an added or
 * kept line its new-side number, a removed line the place it was taken from; null for the headers and anything before the first hunk.
 */
export function newSideLines(text: string): (number | null)[] {
  let next: number | null = null;
  return text.replace(/\r\n/g, '\n').split('\n').map((line) => {
    const hunk = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
    if (hunk) { next = Math.max(1, Number(hunk[1])); return next; }
    if (line.startsWith('diff ')) { next = null; return null; }
    if (next === null) return null;
    if (line.startsWith('-')) return next;
    if (line.startsWith('\\')) return null;
    return next++;
  });
}

/** A diff's lines with their kind, for the changes sheet. */
export function diffLines(text: string): { kind: 'add' | 'del' | 'hunk' | 'meta' | 'same'; text: string }[] {
  return text.replace(/\r\n/g, '\n').split('\n').map((line) => ({
    kind: line.startsWith('+++') || line.startsWith('---') || line.startsWith('diff ') || line.startsWith('index ') ? 'meta'
      : line.startsWith('@@') ? 'hunk' : line.startsWith('+') ? 'add' : line.startsWith('-') ? 'del' : 'same',
    text: line,
  }));
}
