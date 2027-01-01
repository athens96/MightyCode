import type { AgentActivity, LogEntry, RequestSource } from '../store/models';
import { leadingNotices, type DelegationNotice } from './delegationNotice';
import { parseQuestionnaire } from './questionnaire';

export interface ReportSummary {
  history: DelegationNotice[];
  latest: DelegationNotice[];
}

/** Revision numbers belong to a child, never to the order in which the parent received pointers. */
export function summarizeReports(history: DelegationNotice[]): ReportSummary {
  const children = new Map<string, DelegationNotice>();
  const revisions = new Map<string, number>();
  for (const notice of history) {
    const last = children.get(notice.childId);
    // A repeated or delayed pointer cannot clear a wait or failure at the same revision.
    const prior = revisions.get(notice.childId) ?? 0;
    if (last && notice.outcome === 'reported' && (notice.revision ?? 0) <= prior) continue;
    revisions.set(notice.childId, Math.max(prior, notice.revision ?? 0));
    children.set(notice.childId, notice);
  }
  return { history, latest: [...children.values()] };
}

export function reportInput(text: string, source?: RequestSource) {
  const { notices, rest } = leadingNotices(text);
  // A held batch can lead a human send. Even an attachment-only send starts a new request.
  if (source && source.kind !== 'agent' && !rest.trim()) return { notices: [], rest: text, automatic: false };
  const automatic = notices.length > 0 && !rest.trim();
  return { notices, rest, automatic };
}

// Test retries normally get new activity ids. Only match a complete standalone test
// command, never a generic tool name, truncated preview or compound shell script.
function retryKey(activity: AgentActivity) {
  const command = activity.summary.trim();
  const test = activity.kind === 'command'
    && /^(?:(?:npm|pnpm|yarn|bun|go|cargo) test|cargo nextest run|(?:npx )?(?:vitest|jest|pytest)|python3? -m (?:pytest|unittest))(?: [\w./:@=-]+)*$/.test(command)
    && !command.endsWith('...');
  return JSON.stringify([activity.provider, activity.kind, activity.toolName, command, test ? null : activity.id]);
}

/** Project loaded rows only. The original array remains the source for paging, search and reopening history. */
export function reportRows(entries: readonly LogEntry[], opened: ReadonlySet<string>) {
  const summaries = new Map<string, ReportSummary>();
  const owners = new Map<string, string>();
  const hidden = new Set<string>();
  let history: DelegationNotice[] = [];
  let turns: LogEntry[] = [];
  let anchor: LogEntry | undefined;
  const finish = () => {
    if (!anchor) return;
    const id = anchor.id;
    summaries.set(id, summarizeReports(history));
    for (const entry of turns) {
      if (entry === anchor) continue;
      owners.set(entry.id, id);
      if (!opened.has(id)) hidden.add(entry.id);
    }
  };
  // A successful unrelated call (even to the same tool) cannot settle a failure.
  const failures = new Map<string, LogEntry[]>();
  let replies: LogEntry[] = [];
  for (const entry of entries) {
    if (entry.activity) {
      const activity = entry.activity;
      if (activity.id && activity.state === 'error') {
        const key = retryKey(activity);
        const attempts = failures.get(key) ?? [];
        attempts.push(entry);
        failures.set(key, attempts);
      } else if (activity.state === 'completed' && failures.size) {
        const key = retryKey(activity);
        const attempts = failures.get(key);
        if (attempts) turns.push(...attempts);
        failures.delete(key);
      }
      continue;
    }
    if (entry.kind === 'user') {
      const input = reportInput(entry.text, entry.source);
      if (!input.automatic || entry.images?.length) {
        finish();
        failures.clear();
        history = [];
        turns = [];
        anchor = undefined;
      } else {
        turns.push(...replies);
        turns.push(entry);
      }
      replies = [];
      history.push(...input.notices);
      if (input.notices.length) anchor = entry;
    } else if (entry.kind === 'assistant' && entry.phase !== 'commentary' && !parseQuestionnaire(entry.text)) {
      replies.push(entry);
    }
  }
  finish();
  return { summaries, owners, logs: hidden.size ? entries.filter((entry) => !hidden.has(entry.id)) : entries };
}
