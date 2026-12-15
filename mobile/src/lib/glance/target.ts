import type { MobileClient } from '@/api/client';
import { parseBots } from '@/lib/bots';
import { parseCapabilities } from '@/lib/capabilities';
import { parseLoops } from '@/lib/loops';
import { withHostClient } from '@/lib/push/host-lease';
import { glanceScope, stillPaired } from '@/store/glance';
import { hostTasks, taskKey, type GlanceTask } from './model';

export function findWidgetTask(key: string, salt: string | undefined, tasks: GlanceTask[]): GlanceTask | undefined {
  if (!salt || !/^[a-zA-Z0-9_-]{43}$/.test(key)) return;
  return tasks.find((task) => taskKey(salt, task) === key);
}

/** The link itself grants nothing. Fetch the current visible resources, including the pane's workspace, before entering. */
export async function currentTask(
  client: Pick<MobileClient, 'state' | 'info' | 'bots' | 'loops'>,
  task: GlanceTask,
  signal: AbortSignal,
): Promise<boolean> {
  const { hostId: id, hostName: name, pairedAt, kind } = task;
  const caps = kind === 'session' ? [] : parseCapabilities(await client.info(signal));
  if ((kind === 'bot' && !caps.includes('bots')) || (kind === 'loop' && !caps.includes('loops'))) return false;
  // Bot and loop answers do not carry their own revision. Bracket that read with source state
  // so a stopped task or a narrowed workspace cannot survive as an older "working" answer.
  const before = kind === 'session' ? undefined : await client.state({ signal });
  if (signal.aborted) return false;
  const bots = kind === 'bot' ? parseBots(await client.bots(signal)) : undefined;
  const loops = kind === 'loop' ? parseLoops(await client.loops(signal)) : undefined;
  const state = await client.state({ signal });
  if (before) {
    const revision = kind === 'bot' ? 'botsRevision' : 'loopsRevision';
    if (glanceScope(before) !== glanceScope(state) || before.revision > state.revision ||
        before[revision] !== state[revision] ||
        (before[revision] === undefined && before.revision !== state.revision)) return false;
  }
  return !signal.aborted && hostTasks({ id, name, pairedAt, checkedAt: Date.now(), state, bots, loops })
    .some((item) => item.id === task.id && item.kind === kind);
}

type TaskPath = `/host/${string}/${GlanceTask['kind']}/${string}`;

export async function taskPath(task: GlanceTask): Promise<TaskPath | undefined> {
  const { hostId, id, kind, pairedAt } = task;
  const valid = (value: string) => !!value.trim() && !/^\.{1,2}$/.test(value) && !/[\/\\%?#\x00-\x1f]/.test(value);
  // The literal /loop/create route is a form, never a task.
  if (kind === 'loop' && id === 'create') return;
  if (!valid(hostId) || !valid(id) || !stillPaired(hostId, pairedAt)) return;
  const canOpen = await withHostClient(hostId, (client, signal) => currentTask(client, task, signal));
  if (canOpen && stillPaired(hostId, pairedAt)) {
    return `/host/${encodeURIComponent(hostId)}/${kind}/${encodeURIComponent(id)}`;
  }
}
