import type { AgentActivity, LogEntry, RequestSource } from '../store/models';
import { leadingNotices, type DelegationNotice } from './delegationNotice';
import { parseQuestionnaire } from './questionnaire';

export interface ReportSummary {
  history: DelegationNotice[];
  latest: DelegationNotice[];
}

/** Revision numbers belong to a child, never to the order in which the parent received pointers. */
export function summarizeReports(received: DelegationNotice[]): ReportSummary {
  // A steer can be mirrored by a notice turn. Distinct delivery ids at one revision stay distinct.
  const history = [...new Map(received.map((notice) => [notice.raw, notice])).values()];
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

export function reportInput(text: string, source?: RequestSource, attached = false) {
  const { notices, rest } = leadingNotices(text);
  // A held batch can lead a human send. Even an attachment-only send starts a new request.
  if (source && source.kind !== 'agent' && !rest.trim()) return { notices: [], rest: text, automatic: false };
  const automatic = notices.length > 0 && !rest.trim() && !attached;
  return { notices, rest, automatic };
}

// Command summaries do not identify the working directory or prove a retry.
function retryKey(activity: AgentActivity) {
  return JSON.stringify([activity.provider, activity.kind, activity.toolName, activity.summary, activity.id]);
}

export function isAnswer(entry: LogEntry) {
  return entry.kind === 'assistant' && !entry.activity && !entry.images?.length && entry.phase !== 'commentary'
    && entry.phase !== 'partialAnswer' && !!entry.text.trim() && !parseQuestionnaire(entry.text);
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
  // Fold a result only when the same request actually has another answer.
  let lastResult: LogEntry[] = [];
  let replies: LogEntry[] = [];
  let interrupted = false;
  const endTurn = () => {
    if (!interrupted && replies.length) {
      turns.push(...lastResult);
      lastResult = replies;
    }
    replies = [];
  };
  for (const entry of entries) {
    if (entry.activity) {
      const activity = entry.activity;
      if (activity.state === 'waiting') interrupted = true;
      if (activity.id.trim() && activity.state === 'error') {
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
      endTurn();
      const input = reportInput(entry.text, entry.source, !!entry.images?.length);
      interrupted = input.notices.some((notice) => notice.outcome !== 'reported');
      if (!input.automatic) {
        lastResult = [];
        finish();
        failures.clear();
        history = [];
        turns = [];
        anchor = undefined;
      } else {
        turns.push(entry);
      }
      history.push(...input.notices);
      if (input.notices.length) anchor = entry;
    } else if (entry.kind === 'error') {
      interrupted = true;
    } else if (isAnswer(entry)) {
      replies.push(entry);
    }
  }
  endTurn();
  finish();
  return { summaries, owners, logs: hidden.size ? entries.filter((entry) => !hidden.has(entry.id)) : entries };
}
