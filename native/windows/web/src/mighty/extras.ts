// Each diagram block's own parts (BlockExtra), kept from the previous pass wherever they are the same objects, so a block
// memoized on them draws again only when what it shows changed. Pure.
import type { PlanRecord, GraphBlockSize, MightyGraphRun } from '../store/models';
import type { BlockExtra } from './Block';
import { ImagesSuffix, PlanRecordSuffix, reportCards, runOf, suffixOf, type Layout } from './layout';
import { runSteps, stepEntries, stepSuffix } from './flow';
import type { MightyInputs } from './types';
import { reportGroups } from './reportGroups';
import { rollUp } from './rollup';
import { receiptForRun, type VerifyPane } from './verify';

export function sameExtra(a: BlockExtra, b: BlockExtra): boolean {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)]) as Set<keyof BlockExtra>;
  for (const key of keys) if (a[key] !== b[key]) return false;
  return true;
}

export interface ExtrasInput {
  layout: Layout;
  runs: readonly MightyGraphRun[];
  inputs: MightyInputs | null;
  draft: string;
  planHistory: readonly PlanRecord[] | undefined;
  resultSize: GraphBlockSize | undefined;
  planText: string | undefined;
  latest: string | null;
  /** The sizes the user gave blocks: a result without one is measured (MC-531). */
  blockSizes?: Readonly<Record<string, GraphBlockSize>> | null;
  /** The runs whose request's changes the review can show (`runChangesRuns`): their results get its button. */
  changedRuns?: ReadonlySet<string>;
  /** The result blocks drawn as their header alone (layout emptyResultIds). */
  emptyResults?: ReadonlySet<string> | null;
  /** MC-48: the pane's verification receipts: each on the result of the last request it followed. */
  verify?: VerifyPane;
}

export function blockExtras({ layout, runs, inputs, draft, planHistory, resultSize, planText, latest, blockSizes, changedRuns, emptyResults, verify }: ExtrasInput, previous: ReadonlyMap<string, BlockExtra>): Map<string, BlockExtra> {
  const groups = reportGroups(runs);
  const { previous: intermediate, attachments } = groups;
  const cards = reportCards(runs, groups);
  const byRun = new Map(runs.map((r) => [r.id, r]));
  // A run whose file lookup found nothing and one not looked up yet draw the same: an empty list is no list, so the lookup
  // coming back empty does not draw every settled result again.
  const filesOf = (run: MightyGraphRun | undefined) => { const files = run ? inputs?.files[run.id] : undefined; return files && files.length > 0 ? files : undefined; };
  const next = new Map<string, BlockExtra>();
  for (const node of layout.nodes) {
    const run = byRun.get(runOf(node.id) ?? '');
    const suffix = suffixOf(node.id) ?? '';
    let extra: BlockExtra = {};
    switch (node.kind) {
      case 'request':
        extra = { input: run?.input };
        if (run && attachments.has(run.id)) extra.attachedRequest = attachments.get(run.id);
        break;
      case 'work': extra = { entries: run?.rootEntries }; break;
      case 'step': {
        // What the main session recorded during the step: in the request and in the notice turns after it (macOS FlowSteps.entries).
        const steps = run ? runSteps(run) : [];
        const index = steps.findIndex((step) => stepSuffix(step) === suffix);
        if (run && index >= 0) {
          const source = run.sourceRunID;
          const activity = [run, ...runs.filter((r) => r.noticeRun === true && source !== undefined && (r.sourceRunID ?? '').startsWith(source + ':notice:'))];
          const cached = previous.get(node.id)?.entries;
          const entries = stepEntries(index, steps, activity.flatMap((r) => r.rootEntries));
          extra = { entries: cached && cached.length === entries.length && cached.every((e, i) => e === entries[i]) ? cached : entries };
        }
        break;
      }
      case 'agent': { const agent = run?.agents.find((a) => 'agent:' + a.id === suffix); extra = { input: agent?.input, entries: agent?.entries }; break; }
      case 'result': {
        const files = filesOf(run);
        // Every result is as tall as its answer, not only the newest (MC-531), unless the user gave an earlier one a size.
        const own = node.id !== latest && blockSizes?.[node.id] !== undefined;
        const fitted = node.id === latest ? layout.fittedResultID === node.id && !resultSize : !own;
        extra = { entries: run?.resultEntries, finalOutput: run?.finalOutput, files, filesOpen: inputs?.resultFilesRunID === run?.id, fitted, measure: !own };
        if (run && intermediate.has(run.id)) extra.previousReport = true;
        // The request's last result gathers what each of its steps changed (its 결과물 list, rollup.ts).
        const progress = run && run.status === 'completed' ? rollUp(runs, run) : [];
        if (progress.length > 0) extra.progress = progress;
        if (run && changedRuns?.has(run.id)) extra.changes = true;
        if (emptyResults?.has(node.id)) { extra.empty = true; delete extra.measure; }
        const receipt = receiptForRun(verify, run?.id);
        if (receipt) extra.verify = receipt;
        // The newest settled result of a workspace with an approved `verify` and no receipt yet offers 검증 실행.
        else if (verify?.configured && verify.approved && node.id === latest && run?.status === 'completed') extra.verifyOffer = true;
        break;
      }
      case 'draft': extra = { draft: draft }; break;
      case 'plan': extra = { markdown: planText }; break;
      case 'planRecord': extra = { planRecord: planHistory?.find((r) => r.id === suffix.slice(PlanRecordSuffix.length)) }; break;
      case 'resultFiles': {
        const progress = run ? rollUp(runs, run) : [];
        extra = { files: filesOf(run), ...(progress.length > 0 ? { progress } : {}) };
        break;
      }
      case 'images': { const step = suffix.slice(ImagesSuffix.length); extra = { images: run ? { runId: run.id, step, count: inputs?.galleries.find((g) => g.runID === run.id && g.step === step)?.count ?? 0 } : undefined }; break; }
      case 'execution': extra = { execution: inputs?.executionCards[node.id] }; break;
      case 'history': extra = { history: inputs?.history }; break;
    }
    const reports = cards.get(node.id);
    if (reports) extra.reports = reports;
    const before = previous.get(node.id);
    // The host's pushed data (files, an execution's card, the history state, a gallery) arrives as new objects whenever any
    // part of the inputs changed: a part equal by value keeps the object the block was drawn with.
    if (before) {
      for (const key of ['reports', 'files', 'images', 'execution', 'history', 'planRecord', 'progress'] as const) {
        if (extra[key] !== undefined && before[key] !== undefined && extra[key] !== before[key] && JSON.stringify(extra[key]) === JSON.stringify(before[key])) extra = { ...extra, [key]: before[key] };
      }
    }
    next.set(node.id, before && sameExtra(before, extra) ? before : extra);
  }
  return next;
}
