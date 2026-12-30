// MC-151: one turn of a loop: a line that says how it went, and opened, its result, judgement, changes, reason, plan and work.
import { memo, useEffect, useState, type ReactNode } from 'react';
import { useServices } from '../app/context';
import { Markdown } from '../conversation/MarkdownView';
import { useReferenceClick, useReferenceKey } from '../conversation/referenceClick';
import { Icon } from '../icons/Icon';
import { StepDiff } from '../mighty/ResultRollUp';
import { clockOf } from '../shell/reportRules';
import { StatusGlyph } from '../shell/parts';
import { failedCriterionLabel, formatDurationMs, formatUsd, guardFlagWords, improvementChip, improvementName, judgeName, noJudgement, sanitizeDisplayText, verdictChip } from './model';
import { diffShare, splitFilePath } from './report';
import { answerLine, planDone, type LoopRound, type LoopTurn } from './rounds';
import type { IterationOutcome, LoopJudgement, LoopRecord } from './types';

type Tone = 'run' | 'done' | 'err' | 'stop' | 'wait';

const outcomeTone: Record<IterationOutcome, Tone> = { running: 'run', passed: 'done', failed: 'err', stopped: 'stop' };
const outcomeKeys: Record<IterationOutcome, string> = {
  running: 'loop.ui.outcome.running',
  passed: 'loop.ui.outcome.passed',
  failed: 'loop.ui.outcome.failed',
  stopped: 'loop.ui.outcome.stopped',
};
const stepMarks: Readonly<Record<string, string>> = { completed: '✓', in_progress: '▸', cancelled: '–' };

/** How many rows a list shows before the rest is asked for. */
const ROWS = 12;
const WORDS = 4;

/** A turn's name and how it ended, as the strip and the card say them. */
export function turnLabel(turn: LoopTurn, loop: Pick<LoopRecord, 'proposals'>, t: ReturnType<typeof useServices>['t']): { name: string; kind: string; chip: { label: string; tone: Tone } } {
  if (turn.kind === 'improvement') {
    const chip = improvementChip(turn.it, t);
    return { name: improvementName(loop, turn.it, t), kind: t('loop.ui.improve.round', { n: turn.it.round }), chip: { label: chip.label, tone: chip.tone as Tone } };
  }
  const kind = turn.it.kind === 'build' ? t('loop.ui.kind.build') : turn.it.kind === 'repair' ? t('loop.ui.kind.repair') : turn.it.kind;
  const rejected = turn.it.outcome !== 'running' && turn.judgements[0]?.verdict === 'notMet';
  return {
    name: t('loop.ui.iterationNumber', { n: turn.it.n }),
    kind,
    // The checks passed and a judge said no: said as that, not as a pass.
    chip: rejected && (turn.it.outcome === 'passed' || (turn.it.outcome === 'failed' && turn.it.failed.length === 0))
      ? { label: t('loop.ui.round.judgedLacking'), tone: 'wait' }
      : { label: t(outcomeKeys[turn.it.outcome] ?? 'loop.ui.outcome.stopped'), tone: outcomeTone[turn.it.outcome] ?? 'stop' },
  };
}

export function JudgementCard({ judgement }: { judgement: LoopJudgement }) {
  const { t } = useServices();
  const verdict = verdictChip(judgement, t);
  return (
    <div className="loop-round-judgement" data-testid="loop-judgement">
      <div className="loop-iteration-head">
        <span className={'loop-dot tone-' + verdict.tone} aria-hidden="true" />
        <span className={'loop-state-chip tone-' + verdict.tone}>{verdict.label}</span>
        {judgement.agent && <span className="loop-iteration-kind">{[judgeName(judgement.agent), judgement.model].filter(Boolean).join(' · ')}</span>}
        {judgement.sameAgent && <span className="loop-iteration-meta">{t('loop.ui.judge.sameAgent')}</span>}
        <span className="spacer" />
        <span className="loop-iteration-meta">{clockOf(judgement.at) || judgement.at}</span>
      </div>
      {judgement.reason && <p className="loop-judgement-reason">{sanitizeDisplayText(judgement.reason)}</p>}
    </div>
  );
}

function Section({ name, label, note, compact, children }: {
  name: string;
  label: string;
  note?: string;
  compact?: boolean;
  children: ReactNode;
}) {
  return (
    <section className={'loop-round-section' + (compact ? ' compact' : '')} data-testid={'loop-round-' + name}>
      <h4 className="loop-round-label">{label}{note && <span className="loop-round-note">{note}</span>}</h4>
      <div className="loop-round-content">{children}</div>
    </section>
  );
}

function InlineDiffBar({ added, removed }: { added: number; removed: number }) {
  const { addPct, delPct } = diffShare(added, removed);
  if (addPct === 0 && delPct === 0) return null;
  return (
    <span className="loop-diff-bar" aria-hidden="true">
      {addPct > 0 && <span className="loop-diff-bar-add" style={{ width: `${addPct}%` }} />}
      {delPct > 0 && <span className="loop-diff-bar-del" style={{ width: `${delPct}%` }} />}
    </span>
  );
}

export const LoopRoundCard = memo(function LoopRoundCard({ loop, turn, why, round, open, now, onToggle, onReveal }: {
  loop: LoopRecord;
  turn: LoopTurn;
  why: string;
  round: LoopRound | null;
  open: boolean;
  now: number;
  onToggle: (turnKey: string) => void;
  onReveal: (runId: string | null) => void;
}) {
  const { t } = useServices();
  const { name, kind, chip } = turnLabel(turn, loop, t);
  const it = turn.it;
  const iteration = turn.kind === 'iteration';
  const end = it.finishedAt ? Date.parse(it.finishedAt) : turn.running ? now : NaN;
  const took = it.startedAt && end >= Date.parse(it.startedAt) ? formatDurationMs(end - Date.parse(it.startedAt)) : null;
  const flaky = turn.kind === 'iteration' ? turn.it.flaky ?? [] : [];
  const flags = turn.kind === 'improvement' ? turn.it.flags ?? [] : [];
  const failed = it.failed ?? [];
  const line = answerLine(round?.answer ?? '');
  const plan = planDone(round);
  const lacking = turn.judgements[0]?.verdict === 'notMet' ? answerLine(turn.judgements[0].reason) : '';
  const judgeUnavailable = noJudgement(turn.judgements[0]?.verdict) ? answerLine(turn.judgements[0]?.reason ?? '') : '';
  // The snapshots' own count when the round is here (it is what its list shows), else the record's.
  const files = round && round.files.length > 0 ? round.files.length + round.more : it.changedFiles;
  const showFoldedRow = failed.length > 0 || flags.length > 0 || flaky.length > 0 || (!open && (line || lacking || judgeUnavailable || plan.all > 0));

  return (
    <article
      className={'loop-iteration loop-round tone-' + chip.tone + (turn.running ? ' current' : '') + (open ? ' open' : '')}
      id={'loop-turn-' + turn.key}
      data-testid={iteration ? 'loop-iteration' : 'loop-improvement'}
      data-turn={turn.key}
    >
      <div className="loop-iteration-head">
        <button
          type="button"
          className="loop-round-toggle"
          data-testid="loop-round-toggle"
          aria-expanded={open}
          aria-controls={'loop-round-body-' + turn.key}
          title={t(open ? 'loop.ui.round.close' : 'loop.ui.round.open')}
          onClick={() => onToggle(turn.key)}
        >
          <Icon name={open ? 'chevron-down' : 'chevron-right'} size={12} weight={2.4} className="loop-round-chevron" />
          {turn.running ? <StatusGlyph tone="run" size={13} /> : <span className={'loop-dot tone-' + chip.tone} aria-hidden="true" />}
          <span className="loop-iteration-n">{name}</span>
        </button>
        <span className="loop-iteration-kind">{kind}</span>
        <span className={'loop-state-chip tone-' + chip.tone}>{chip.label}</span>
        <div className="loop-iteration-metrics">
          {took && <span className="loop-iteration-meta">{took}</span>}
          <span className="loop-iteration-meta mono">{formatUsd(it.costUsd)}</span>
          {files > 0 && (
            <span className="loop-iteration-meta loop-iteration-diff">
              <span>{t('loop.ui.iteration.changedFiles', { count: files })}</span>
              <InlineDiffBar added={it.added} removed={it.removed} />
              <span className="loop-diff-add">+{it.added}</span>{' '}
              <span className="loop-diff-del">−{it.removed}</span>
            </span>
          )}
        </div>
        <span className="spacer" />
        {(iteration || turn.runId) && (
          <button type="button" className="link-button loop-round-reveal" data-testid="loop-iteration-reveal" onClick={() => onReveal(turn.runId)}>
            {t('loop.ui.action.viewInPane')} →
          </button>
        )}
      </div>

      {showFoldedRow && (
        <div className="loop-iteration-body">
          {flaky.length > 0 && (
            <span className="loop-iteration-flaky" data-testid="loop-iteration-flaky" title={flaky.map((id) => failedCriterionLabel(id, loop.criteria)).join('\n')}>
              {t('loop.ui.iteration.flaky', { count: flaky.length })}
            </span>
          )}
          {failed.map((id) => <span key={id} className="loop-criterion-chip status-failed">✗ {failedCriterionLabel(id, loop.criteria)}</span>)}
          {flags.map((flag) => <span key={flag} className="loop-criterion-chip status-failed">✗ {guardFlagWords(flag, t)}</span>)}
          {!open && lacking && (
            <span className="loop-criterion-chip status-pending loop-round-lacking" data-testid="loop-round-lacking" title={sanitizeDisplayText(turn.judgements[0]?.reason ?? '')}>
              {t('loop.ui.round.lacking', { reason: sanitizeDisplayText(lacking) })}
            </span>
          )}
          {!open && judgeUnavailable && <span className="loop-criterion-chip status-pending loop-round-lacking" data-testid="loop-round-judge-unavailable" title={sanitizeDisplayText(turn.judgements[0]?.reason ?? '')}>{t('loop.ui.round.judgeUnavailable', { reason: sanitizeDisplayText(judgeUnavailable) })}</span>}
          {!open && (line
            ? <span className="loop-round-line" data-testid="loop-round-line">{sanitizeDisplayText(line)}</span>
            : plan.all > 0 && <span className="loop-round-line">{t('loop.ui.round.planCount', { done: plan.done, all: plan.all })}</span>)}
        </div>
      )}

      {open && (
        <div className="loop-round-body" id={'loop-round-body-' + turn.key} data-testid="loop-round-body">
          {round ? (
            <RoundBody loop={loop} round={round} judgements={turn.judgements} why={why} />
          ) : (
            <>
              <Asked why={why} asked="" />
              <p className="loop-after-empty">{t(turn.running ? 'loop.ui.round.starting' : 'loop.ui.round.none')}</p>
              {turn.judgements.length > 0 && (
                <Section name="judged" label={t('loop.ui.judge.title')}>
                  {turn.judgements.map((judgement, index) => <JudgementCard key={judgement.at + String(index)} judgement={judgement} />)}
                </Section>
              )}
            </>
          )}
        </div>
      )}
    </article>
  );
});

function Asked({ why, asked }: { why: string; asked: string }) {
  const { t } = useServices();
  const [whole, setWhole] = useState(false);
  return (
    <Section name="why" label={t('loop.ui.round.why')} compact>
      <div className="loop-round-why-row">
        <span>{why}</span>
        {asked && (
          <button type="button" className="link-button" aria-expanded={whole} onClick={() => setWhole(!whole)}>
            {t(whole ? 'loop.ui.round.hideAsked' : 'loop.ui.round.showAsked')}
          </button>
        )}
      </div>
      {whole && <p className="loop-round-asked">{asked}</p>}
    </Section>
  );
}

/** Inverted-pyramid turn details: Result & Judgement & Changes first, followed by Why, Plan and Work. */
function RoundBody({
  loop,
  round,
  judgements,
  why,
}: {
  loop: LoopRecord;
  round: LoopRound;
  judgements: readonly LoopJudgement[];
  why: string;
}) {
  const { t } = useServices();
  const plan = planDone(round);
  const uses = Object.entries(round.uses).sort((a, b) => b[1] - a[1]);
  const workEmpty = uses.length === 0 && round.said.length === 0 && round.helpers.length === 0;
  const planPct = plan.all > 0 ? Math.round((plan.done / plan.all) * 100) : 0;

  return (
    <>
      <Section name="result" label={t('loop.ui.round.result')}>
        {round.checks.length > 0 && (
          <ul className="loop-round-checks">
            {round.checks.map((check) => (
              <li key={check.id} className={'loop-progress-check ' + (check.passed === true ? 'passed' : check.passed === false ? 'failed' : 'waiting')}>
                <span className="loop-progress-mark" aria-hidden="true">{check.passed === true ? '✓' : check.passed === false ? '✗' : '◌'}</span>
                <span className="loop-progress-name">{failedCriterionLabel(check.id, loop.criteria)}</span>
                <span className="loop-progress-line" title={check.summary}>{check.summary}</span>
                <span className="loop-progress-time mono">{formatDurationMs(check.durationMs) ?? ''}</span>
              </li>
            ))}
          </ul>
        )}
        {round.answer ? <Answer text={round.answer} /> : round.live && <span className="loop-after-empty">{t('loop.ui.round.working')}</span>}
        {!round.answer && !round.live && round.checks.length === 0 && <span className="loop-after-empty">{t('loop.ui.round.noAnswer')}</span>}
      </Section>

      {judgements.length > 0 && (
        <Section name="judged" label={t('loop.ui.judge.title')}>
          {judgements.map((judgement, index) => <JudgementCard key={judgement.at + String(index)} judgement={judgement} />)}
        </Section>
      )}

      <Files loop={loop} round={round} />

      <div className="loop-round-process">
        <Asked why={why} asked={round.asked} />
        <Section name="plan" label={t('loop.ui.round.plan')} note={plan.all > 0 ? `${plan.done}/${plan.all}` : undefined} compact={plan.all === 0}>
          {plan.all === 0 ? <span className="loop-after-empty">{t('loop.ui.round.noPlan')}</span> : (
            <>
              <span className={'loop-meter loop-round-plan-meter' + (plan.done === plan.all ? ' done' : '')} aria-hidden="true">
                <span className="loop-meter-fill" style={{ width: `${planPct}%` }} />
              </span>
              <ol className="loop-round-steps">
                {round.plan.map((step, index) => {
                  const took = step.startedAt && step.endedAt ? formatDurationMs(Date.parse(step.endedAt) - Date.parse(step.startedAt)) : null;
                  return (
                    <li key={index} className={'loop-round-step ' + step.status}>
                      <span className="loop-round-mark" aria-hidden="true">{stepMarks[step.status] ?? '○'}</span>
                      <span className="loop-round-step-text">{step.text}</span>
                      {took && <span className="loop-iteration-meta">{took}</span>}
                      {step.files > 0 && <span className="loop-iteration-meta">{t('loop.ui.iteration.changedFiles', { count: step.files })}</span>}
                    </li>
                  );
                })}
              </ol>
            </>
          )}
        </Section>
        <Section name="work" label={t('loop.ui.round.work')} compact={workEmpty}>
          {(uses.length > 0 || round.helpers.length > 0) && (
            <div className="loop-round-uses">
              {uses.map(([kind, count]) => <span key={kind} className="loop-iteration-kind">{useWords(kind, t)} {count}</span>)}
              {round.helpers.length > 0 && <span className="loop-iteration-kind" title={round.helpers.map((h) => h.title).join('\n')}>{t('loop.ui.round.helpers', { count: round.helpers.length })}</span>}
            </div>
          )}
          <Said said={round.said} />
          {workEmpty && <span className="loop-after-empty">{t('loop.ui.round.noWork')}</span>}
        </Section>
      </div>
    </>
  );
}

function useWords(kind: string, t: ReturnType<typeof useServices>['t']): string {
  return ['read', 'edit', 'command', 'tool'].includes(kind) ? t('loop.ui.round.use.' + kind) : t('loop.ui.round.use.tool');
}

function Said({ said }: { said: LoopRound['said'] }) {
  const { t } = useServices();
  const [all, setAll] = useState(false);
  const shown = all ? said : said.slice(-WORDS);
  if (said.length === 0) return null;
  return (
    <>
      {said.length > WORDS && (
        <button type="button" className="link-button" onClick={() => setAll(!all)}>
          {all ? t('loop.ui.round.fewer') : t('loop.ui.round.earlier', { count: said.length - WORDS })}
        </button>
      )}
      <ul className="loop-round-said">
        {shown.map((one, index) => (
          <li key={(one.at ?? '') + String(index)}>
            {one.at && <span className="loop-iteration-meta">{clockOf(one.at)}</span>}
            <span>{one.text}</span>
          </li>
        ))}
      </ul>
    </>
  );
}

function Answer({ text }: { text: string }) {
  const { t } = useServices();
  const onReferenceClick = useReferenceClick();
  const onReferenceKey = useReferenceKey();
  const long = text.length > 900 || text.split('\n').length > 14;
  const [whole, setWhole] = useState(false);
  return (
    <div className="loop-round-answer" data-testid="loop-round-answer" onClick={onReferenceClick} onKeyDown={onReferenceKey}>
      <div className={long && !whole ? 'loop-round-answer-cut' : undefined}><Markdown text={text} /></div>
      {long && <button type="button" className="link-button" aria-expanded={whole} onClick={() => setWhole(!whole)}>{t(whole ? 'loop.ui.round.fewer' : 'loop.ui.round.wholeAnswer')}</button>}
    </div>
  );
}

function Files({ loop, round }: { loop: LoopRecord; round: LoopRound }) {
  const { t } = useServices();
  const [all, setAll] = useState(false);
  const [showing, setShowing] = useState<string | null>(null);
  // A turn read again has another list: a diff of a file it no longer has is closed.
  useEffect(() => { setShowing((path) => (path !== null && round.files.some((f) => f.path === path) ? path : null)); }, [round.files]);
  const shown = all ? round.files : round.files.slice(0, ROWS);
  const readable = !!round.base && !!round.tree;
  return (
    <Section name="changes" label={t('loop.ui.round.changes')} note={round.files.length > 0 ? String(round.files.length + round.more) : undefined} compact={round.files.length === 0}>
      {round.files.length === 0 && <span className="loop-after-empty">{t(round.live ? 'loop.ui.round.noChangesYet' : 'loop.ui.round.noChanges')}</span>}
      {round.files.length > 0 && (
        <ul className="loop-round-files">
          {shown.map((file) => {
            const { dir, name } = splitFilePath(file.path);
            const isOpen = showing === file.path;
            return (
              <li key={file.path}>
                <button
                  type="button"
                  className={'loop-round-file' + (isOpen ? ' open' : '')}
                  data-testid="loop-round-file"
                  disabled={!readable}
                  aria-expanded={readable ? isOpen : undefined}
                  title={readable ? t(isOpen ? 'graph.rollUp.hideDiff' : 'graph.rollUp.showDiff') : undefined}
                  onClick={() => setShowing(isOpen ? null : file.path)}
                >
                  <span className={'loop-round-file-status status-' + file.status}>{file.status}</span>
                  <span className="loop-round-file-path mono" title={file.status === 'R' && file.oldPath ? sanitizeDisplayText(file.oldPath) + ' → ' + sanitizeDisplayText(file.path) : sanitizeDisplayText(file.path)}>
                    {file.status === 'R' && file.oldPath ? (
                      <>
                        <span className="loop-file-dir">{sanitizeDisplayText(file.oldPath)} → </span>
                        <span className="loop-file-name">{sanitizeDisplayText(file.path)}</span>
                      </>
                    ) : (
                      <>
                        {dir && <span className="loop-file-dir">{sanitizeDisplayText(dir)}</span>}
                        <span className="loop-file-name">{sanitizeDisplayText(name)}</span>
                      </>
                    )}
                  </span>
                  {file.added !== undefined && file.removed !== undefined && (
                    <InlineDiffBar added={file.added} removed={file.removed} />
                  )}
                  {file.added !== undefined && <span className="loop-diff-add">+{file.added}</span>}
                  {file.removed !== undefined && <span className="loop-diff-del">−{file.removed}</span>}
                </button>
                {isOpen && readable && <StepDiff paneId={loop.paneId} section={{ base: round.base!, tree: round.tree! }} file={file} t={t} />}
              </li>
            );
          })}
        </ul>
      )}
      {round.files.length > ROWS && (
        <button type="button" className="link-button" onClick={() => setAll(!all)}>
          {all ? t('loop.ui.round.fewer') : t('loop.ui.round.moreFiles', { count: round.files.length - ROWS })}
        </button>
      )}
      {round.more > 0 && <span className="loop-after-empty">{t('loop.ui.round.filesNotListed', { count: round.more })}</span>}
    </Section>
  );
}
