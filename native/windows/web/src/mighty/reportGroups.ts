import type { MightyGraphRun } from '../store/models';
import { type DelegationNotice, leadingNotices } from '../conversation/delegationNotice';
import { reportInput, summarizeReports, type ReportSummary } from '../conversation/reports';
import { parseQuestionnaire } from '../conversation/questionnaire';
import { quietNotice } from './notice';
import { requestOf } from './rollup';

/** A queued pointer opens a regular run. Claude can instead record a steer and a
 * :notice: turn for the same delivery. Keep the graph ids intact for navigation. */
export function reportGroups(runs: readonly MightyGraphRun[]) {
  const groups = new Map<string, { history: DelegationNotice[]; runs: MightyGraphRun[]; seen: Set<string> }>();
  const roots = new Map<string, string>();
  let current: string | undefined;
  for (const run of runs) {
    const input = reportInput(run.input, run.source);
    const root = requestOf(run.id);
    if (!run.noticeRun) {
      if (!current || !input.automatic) current = run.id;
      roots.set(root, current);
    }
    const key = roots.get(root) ?? root;
    const group = groups.get(key) ?? { history: [], runs: [], seen: new Set<string>() };
    groups.set(key, group);
    if (!quietNotice(run)) group.runs.push(run);
    const collect = (notices: DelegationNotice[]) => {
      for (const notice of notices) {
        if (!group.seen.has(notice.raw)) group.history.push(notice);
        group.seen.add(notice.raw);
      }
    };
    collect(input.notices);
    for (const agent of run.agents) {
      if (agent.kind === 'steer') collect(leadingNotices(agent.input).notices);
    }
  }
  const summaries = new Map<string, ReportSummary>();
  const previous = new Set<string>();
  for (const group of groups.values()) {
    const last = group.runs.at(-1);
    if (!last || !group.history.length) continue;
    summaries.set(last.id, summarizeReports(group.history));
    for (const run of group.runs) {
      if (run === last || run.status !== 'completed' || parseQuestionnaire(run.finalOutput ?? '')) continue;
      if (run.resultEntries.every((e) => e.kind === 'assistant' && !e.activity && !e.images?.length && !parseQuestionnaire(e.text))) {
        previous.add(run.id);
      }
    }
  }
  return { summaries, previous };
}
