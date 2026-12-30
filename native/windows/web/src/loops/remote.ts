// MC-293: the loops of connected computers (the remote mirror). They run on their computer — its agent, checks, judge, worktree and
// merge — and this computer only watches and steers them through `remoteLoopAction`, so no file ever moves between the two.
import { isFinished } from './model';
import type { LoopRecord, RemoteLoopGroup } from './types';

/** What a remote loop's row and detail are selected by: its computer and its id there (ids of two computers never meet). */
export function remoteLoopKey(connectionId: string, loopId: string): string {
  return `remote:${connectionId}:${loopId}`;
}

/** Whether a selected loop id names a connected computer's loop. */
export function isRemoteLoopKey(key: string | null | undefined): key is string {
  return typeof key === 'string' && key.startsWith('remote:');
}

/** The group and loop a remote key names; null when that computer no longer lists it. */
export function findRemoteLoop(
  groups: readonly RemoteLoopGroup[] | undefined,
  key: string | null | undefined,
): { group: RemoteLoopGroup; loop: LoopRecord } | null {
  if (!isRemoteLoopKey(key)) return null;
  for (const group of groups ?? []) {
    const prefix = remoteLoopKey(group.connectionId, '');
    if (!key.startsWith(prefix)) continue;
    const id = key.slice(prefix.length);
    const loop = group.loops.find((l) => l.id === id);
    if (loop) return { group, loop };
  }
  return null;
}

/** The verbs a connected computer's loop takes from here (the host's phone handlers: `forget` is its 루프 완료). */
export type RemoteLoopVerb = 'pause' | 'resume' | 'stop' | 'note' | 'proposal' | 'merge' | 'forget';

/** What can be done to a remote loop now: nothing while its computer is not connected; otherwise what its state allows, as on the
 *  loop's own computer (병합 for a passed loop of a bot not yet merged, 완료 for a finished one not yet completed). */
export function remoteLoopVerbs(loop: LoopRecord, live: boolean): RemoteLoopVerb[] {
  if (!live) return [];
  const verbs: RemoteLoopVerb[] = [];
  if (loop.state === 'running') {
    verbs.push(loop.pausing ? 'resume' : 'pause', 'stop', 'note');
  } else if (loop.state === 'paused') {
    verbs.push('resume', 'stop', 'note');
  }
  // MC-573: the person's word on its proposals: one that waits, or whether later ones are asked about.
  if (loop.proposals && !isFinished(loop)) verbs.push('proposal');
  const merging = loop.mergeStep && loop.mergeStep.stage !== 'stuck';
  if (loop.state === 'passed' && loop.bot && !loop.completedAt && !loop.mergedCommit && !merging) verbs.push('merge');
  if (isFinished(loop) && !loop.completedAt) verbs.push('forget');
  return verbs;
}

/** The groups as the tab lists them: the search kept to matching loops (a group stays, so its computer's state still shows). */
export function filterRemoteGroups(
  groups: readonly RemoteLoopGroup[] | undefined,
  matches: (loop: LoopRecord) => boolean,
): RemoteLoopGroup[] {
  return (groups ?? []).map((group) => ({ ...group, loops: group.loops.filter(matches) }));
}

/** The words under a computer's group header: why nothing (or not everything) is shown, or none. */
export function remoteGroupNote(group: RemoteLoopGroup): { key: string; text?: string } | null {
  if (group.error) return { key: 'error', text: group.error };
  if (!group.live) return { key: 'loop.ui.remote.disconnected' };
  if (!group.enabled) return { key: 'loop.ui.remote.off' };
  if (group.loops.length === 0) return { key: 'loop.ui.remote.empty' };
  if (group.cut) return { key: 'loop.ui.remote.cut' };
  return null;
}
