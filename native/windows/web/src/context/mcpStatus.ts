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
function failure(reason: string): Signal | undefined {
  if (/\b(?:auth(?:entication|orization)? required|requires? (?:authentication|authorization)|needs? (?:auth|login)|login required|401 unauthorized|invalid_token)\b/i.test(reason)) return 'auth';
  if (/^(?:failed|connection failed|disconnected|timed out|error connecting|startup failed)\b/i.test(reason)) return 'failed';
}

function diagnostic(line: string, name: string, provider: string): Signal | undefined {
  const text = line.replace(/\x1b\[[\d;:]*m/g, '').trim()
    .replace(/^Codex [^·]{1,32} · /, '')
    .replace(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)\s+/, '')
    .replace(/^(?:WARN(?:ING)?|ERROR|INFO):?\s+/i, '');
  if (provider === 'codex') {
    const trace = /^(?:codex_mcp_startup:\s*)?MCP server unavailable\s+server_name="([\w.-]+)"\s+reason="((?:[^"\\]|\\.)*)"/.exec(text);
    if (trace && trace[1] === name) {
      const reason = trace[2]!;
      if (/^startup still pending; omitted from this turn\b/i.test(reason)) return 'omitted';
      if (/^startup still pending\b/i.test(reason)) return 'starting';
      return failure(reason) ?? 'failed';
    }
  }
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
  return failure(status);
}

// Codex flattens server and tool into a single display string. Multiple possible
// boundaries (including overlapping underscores in CLI aliases) cannot identify a server.
function observedTool(label: string, server: string, provider: string): string | undefined {
  const codex = provider === 'codex';
  const separator = codex ? '.' : '__';
  if (codex === label.startsWith('mcp__')) return;
  const pair = codex ? label : label.slice('mcp__'.length);
  const boundary = pair.indexOf(separator);
  if (boundary <= 0 || boundary !== pair.lastIndexOf(separator) || pair.slice(0, boundary) !== server) return;
  const tool = pair.slice(boundary + separator.length);
  return /^[\w.-]+$/.test(tool) ? tool : undefined;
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
    if (entry.kind !== 'system' && entry.kind !== 'output' && entry.kind !== 'error') continue;
    const at = Date.parse(entry.timestamp);
    const activity = entry.activity;
    if (!(at >= since && at <= until) || (entry.provider ?? activity?.provider) !== provider) continue;
    let signal: Signal | undefined;
    if (activity) {
      if (activity.provider !== provider || activity.state !== 'completed') continue;
      const tool = observedTool(activity.toolName ?? '', name, provider);
      if (!tool) continue;
      tools.add(tool);
      signal = 'ready';
    } else {
      signal = diagnostic(entry.text, name, provider);
    }
    if (!signal) continue;
    if (signal === 'omitted') omitted = true;
    if (observedAt !== undefined && at < observedAt) continue;
    observedAt = at;
    connection = signal === 'omitted' ? 'starting' : signal;
  }
  const turn = tools.size ? 'used' : omitted ? 'excluded'
    : connection === 'auth' || connection === 'failed' ? 'unavailable' : 'unconfirmed';
  return { connection, turn, tools: tools.size, observedAt };
}
