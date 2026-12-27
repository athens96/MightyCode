import { summarizeWork, type WorkSummary, type workText } from '@mobile/api/my-work';
import type { PaneInfo, ShellModel } from '../shell/types';

type Source = Pick<PaneInfo, 'id' | 'pendingQuestions' | 'pendingPermissions'> & { waiting?: number };

// A notification can outlive a request, and opening a pane clears its dot before any answer.
export function waitingPanes<T extends Source>(panes: readonly T[] = []): T[] {
  return panes.filter((pane) => (pane.waiting ?? 0) > 0 || (pane.pendingQuestions ?? 0) > 0 || (pane.pendingPermissions ?? 0) > 0);
}

function decision({ id, pendingQuestions, pendingPermissions, waiting }: Source) {
  return { id, pendingQuestions, pendingPermissions, waitingCount: waiting };
}

export function decisionCounts(pane: Source) {
  return summarizeWork([decision(pane)]);
}

interface DesktopWork {
  waiting: PaneInfo[];
  summary: WorkSummary;
  offline: Set<string>;
}

const cache = new WeakMap<ShellModel, DesktopWork>();
const empty: DesktopWork = { waiting: [], summary: summarizeWork([]), offline: new Set() };

// The host retains a disconnected mirror's last rows. Keep its cached requests out of every decision surface.
// Shells are immutable, and can be shared by many unrelated store updates while a pane streams output.
export function desktopWork(shell: ShellModel | null): DesktopWork {
  if (!shell) return empty;
  const cached = cache.get(shell);
  if (cached) return cached;
  const offline = new Set<string>();
  let checkingMirror = false;
  for (const workspace of shell.workspaces ?? []) {
    if (workspace.local || workspace.ssh || (!workspace.server && !workspace.mirror)) continue;
    const server = shell.servers?.find((s) => s.id === workspace.server);
    if (!server?.connected || (workspace.mirror && server.tone === 'wait')) {
      offline.add(workspace.id);
      if (workspace.mirror) checkingMirror = true;
    }
  }
  const candidates = waitingPanes(shell.panes);
  const waiting = candidates.filter((pane) => !offline.has(pane.workspaceId));
  const summary = summarizeWork(candidates.map((pane) => ({ ...decision(pane), connected: !offline.has(pane.workspaceId) })));
  // A mirror with zero cached requests is still unknown. A saved server without an open workspace is irrelevant.
  summary.checking ||= checkingMirror;
  const work = { waiting, summary, offline };
  cache.set(shell, work);
  return work;
}

export function decisionLabel(summary: WorkSummary, text: ReturnType<typeof workText>) {
  return [summary.requests ? text.summary(summary) : '', summary.checking ? text.checking : ''].filter(Boolean).join(' · ');
}

// The same pane might already be showing the next card. Never transfer an open decision to it.
export function selectedWaiting<T extends Source & { pendingRequestId?: string }>(
  panes: readonly T[], selected: { id: string; requestId?: string } | null,
): T | undefined {
  return selected ? panes.find((pane) => pane.id === selected.id && pane.pendingRequestId === selected.requestId) : undefined;
}
