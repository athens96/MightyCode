import type { LogEntry, MightyGraphRun } from '../store/models';
import { type DelegationNotice, leadingNotices } from '../conversation/delegationNotice';
import { isAnswer, reportInput, summarizeReports, type ReportSummary } from '../conversation/reports';
import { parseQuestionnaire } from '../conversation/questionnaire';
import { quietNotice } from './notice';
import { requestOf } from './rollup';

/** A queued pointer opens a regular run. Claude can instead record a steer and a
 * :notice: turn for the same delivery. Keep the graph ids intact for navigation. */
export function reportGroups(runs: readonly MightyGraphRun[]) {
  const groups = new Map<string, { history: DelegationNotice[]; runs: MightyGraphRun[] }>();
  const attachments = new Map<string, LogEntry>();
  const roots = new Map<string, string>();
  const interrupted = new Set<string>();
  let current: string | undefined;
  for (const run of runs) {
    const user = run.rootEntries.find((entry) => entry.kind === 'user' && !entry.activity);
    const input = reportInput(run.input, run.source ?? user?.source, !!user?.images?.length);
    if (input.notices.length && user?.images?.length) attachments.set(run.id, user);
    const root = requestOf(run.id);
    if (!run.noticeRun) {
      if (!current || !input.automatic) current = run.id;
      roots.set(root, current);
    }
    const key = roots.get(root) ?? root;
    const group = groups.get(key) ?? { history: [], runs: [] };
    groups.set(key, group);
    if (!quietNotice(run)) group.runs.push(run);
    const collect = (notices: DelegationNotice[]) => {
      for (const notice of notices) {
        if (notice.outcome !== 'reported') interrupted.add(run.id);
        group.history.push(notice);
      }
    };
    collect(input.notices);
    for (const agent of run.agents) {
      if (agent.kind === 'steer') collect(leadingNotices(agent.input).notices);
    }
  }
  const summaries = new Map<string, ReportSummary>();
  const previous = new Set<string>();
  // The timeline keeps history open by request even when a later notice moves its summary.
  const requests = new Map<string, { id: string; summary: string; answer?: string }>();
  for (const [id, group] of groups) {
    const last = group.runs.at(-1);
    if (!last || !group.history.length) continue;
    summaries.set(last.id, summarizeReports(group.history));
    let answer: string | undefined;
    for (const run of group.runs) {
      if (run.status !== 'completed' || interrupted.has(run.id) || parseQuestionnaire(run.finalOutput ?? '')) continue;
      if (run.rootEntries.some((e) => e.kind === 'error' || e.activity?.state === 'waiting')) continue;
      if (run.resultEntries.length ? !run.resultEntries.every(isAnswer) : !run.finalOutput?.trim()) continue;
      if (answer) previous.add(answer);
      answer = run.id;
    }
    const request = { id, summary: last.id, answer };
    for (const run of group.runs) requests.set(run.id, request);
  }
  return { summaries, previous, attachments, requests };
}
