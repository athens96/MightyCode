import type { RunSession } from '../store/models';

export type Connection = 'unknown' | 'ready' | 'starting' | 'auth' | 'failed';
type Signal = Exclude<Connection, 'unknown'> | 'omitted';
export interface McpStatus {
  connection: Connection;
  turn: 'used' | 'excluded' | 'unavailable' | 'unconfirmed';
  tools: number;
  observedAt?: number;
}

const unknownStatus: McpStatus = { connection: 'unknown', turn: 'unconfirmed', tools: 0 };

// The run manager keeps stderr as output and Codex item warnings as localized system lines.
// Accept only a named MCP diagnostic. Never pass its detail, activity output or arguments to the view.
function diagnostic(line: string, name: string): Signal | undefined {
  const text = line.trim().replace(/^Codex [^·]{1,32} · /, '').replace(/^WARN(?:ING)?:\s*/i, '');
  const omitted = /^MCP startup still pending; omitted from this turn:\s*(.+)$/i.exec(text);
  if (omitted) {
    return omitted[1]!.split(',').some((s) => s.trim().replace(/^[`'"]|[`'"]$/g, '') === name) ? 'omitted' : undefined;
  }
  const match = /^MCP(?: client for| server|:)\s+[`'"]?([\w.-]+)[`'"]?(?:\s*:\s*|\s+)(.+)$/i.exec(text);
  if (!match || match[1] !== name) return;
  const status = match[2]!;
  if (/^startup still pending; omitted from this turn\b/i.test(status)) return 'omitted';
  if (/^(?:ready|connected)\b/i.test(status)) return 'ready';
  if (/^(?:starting|startup still pending|pending)\b/i.test(status)) return 'starting';
  if (/\b(?:auth(?:entication|orization)? required|needs? (?:auth|login)|login required|401 unauthorized)\b/i.test(status)) return 'auth';
  if (/^(?:failed|connection failed|disconnected|timed out)\b/i.test(status)) return 'failed';
}

// Count distinct successful calls as a lower bound. A ready notification alone cannot establish
// inclusion in a turn whose tool list was already frozen.
export function requestStatus(session: RunSession | undefined, name: string, provider: string): McpStatus {
  if (!session || session.provider !== provider || session.kind === 'shell') return unknownStatus;
  const { logs } = session;
  const start = logs.findLastIndex((entry) => entry.kind === 'user');
  const request = logs[start];
  if (!request || (request.provider && request.provider !== provider)) return unknownStatus;
  const since = Math.max(Date.parse(request.timestamp), Date.parse(session.runTiming?.startedAt ?? request.timestamp));
  const until = session.runTiming?.finishedAt && !session.runTiming.isApproximate
    ? Date.parse(session.runTiming.finishedAt) : Infinity;
  const tools = new Set<string>();
  let connection: Connection = 'unknown';
  let observedAt: number | undefined;
  let omitted = false;
  for (let i = start + 1; i < logs.length; i++) {
    const entry = logs[i]!;
    const at = Date.parse(entry.timestamp);
    const activity = entry.activity;
    if (!(at >= since && at <= until) || (entry.provider ?? activity?.provider) !== provider) continue;
    let signal: Signal | undefined;
    if (activity) {
      if (activity.provider !== provider || activity.state !== 'completed') continue;
      const tool = activity.toolName ?? '';
      const prefix = [`mcp__${name}__`, ...(provider === 'codex' ? [name + '.'] : [])].find((p) => tool.startsWith(p));
      if (!prefix || (tool.startsWith('mcp__') && tool.slice(prefix.length).includes('__')) || !/^[\w-]+$/.test(tool.slice(prefix.length))) continue;
      tools.add(tool.slice(prefix.length));
      signal = 'ready';
    } else if (entry.kind === 'system' || entry.kind === 'output' || entry.kind === 'error') {
      signal = diagnostic(entry.text, name);
    }
    if (!signal) continue;
    if (signal === 'omitted') omitted = true;
    if (observedAt !== undefined && at < observedAt) continue;
    observedAt = at;
    connection = signal === 'omitted' ? 'starting' : signal;
  }
  const turn = omitted ? 'excluded' : connection === 'auth' || connection === 'failed' ? 'unavailable'
    : tools.size && connection === 'ready' ? 'used' : 'unconfirmed';
  return { connection, turn, tools: tools.size, observedAt };
}
