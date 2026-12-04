// MC-231: the end of a loop: the final report's "what it did" and "what changed", and the bar under it that merges, then finishes the loop.
import { memo, useEffect, useState } from 'react';
import { useServices } from '../app/context';
import { Markdown } from '../conversation/MarkdownView';
import { Icon } from '../icons/Icon';
import { turnLabel } from './LoopRoundCard';
import { reportSteps, type LoopReportSummary as ReportData } from './report';
import { whyTurn, type LoopRoundsAnswer } from './rounds';
import type { LoopRecord } from './types';

/** How many turns the report tells before the rest is asked for. */
const STEPS_SHOWN = 6;

/** What a finished loop did, turn by turn, then what is different now. */
export function LoopFinalReport({ loop, report, rounds, onJumpToTurn }: {
  loop: LoopRecord;
  report: ReportData;
  rounds: LoopRoundsAnswer | null;
  onJumpToTurn: (turnKey: string) => void;
}) {
  const { t } = useServices();
  const [allSteps, setAllSteps] = useState(false);
  const [wholeResult, setWholeResult] = useState(false);
  useEffect(() => { setAllSteps(false); setWholeResult(false); }, [loop.id]);

  const steps = reportSteps(report.turns, rounds);
  const shown = allSteps ? steps : steps.slice(0, STEPS_SHOWN);
  const { conclusion, changes } = report;
  const longResult = conclusion !== null && (conclusion.answer.length > 1800 || conclusion.answer.split('\n').length > 28);

  return (
    <>
      {steps.length > 0 && (
        <section className="loop-final-part" data-testid="loop-final-did">
          <h4 className="loop-final-label">{t('loop.ui.final.did')}</h4>
          <ol className="loop-final-steps">
            {shown.map(({ turn, index, summary }) => {
              const label = turnLabel(turn, t);
              return (
                <li key={turn.key}>
                  <button type="button" className="loop-final-step" data-testid="loop-final-step" onClick={() => onJumpToTurn(turn.key)}>
                    <span className={'loop-dot tone-' + label.chip.tone} aria-hidden="true" />
                    <span className="loop-final-step-name">{label.name}</span>
                    <span className="loop-final-step-text">{summary || whyTurn(loop, report.turns, index, t)}</span>
                    <span className={'loop-state-chip tone-' + label.chip.tone}>{label.chip.label}</span>
                  </button>
                </li>
              );
            })}
          </ol>
          {steps.length > STEPS_SHOWN && (
            <button type="button" className="link-button" aria-expanded={allSteps} onClick={() => setAllSteps((open) => !open)}>
              {allSteps ? t('loop.ui.round.fewer') : t('loop.ui.final.moreSteps', { count: steps.length - STEPS_SHOWN })}
            </button>
          )}
        </section>
      )}

      <section className="loop-final-part" data-testid="loop-final-changed">
        <h4 className="loop-final-label">{t('loop.ui.final.changed')}</h4>
        {conclusion && (
          <div className="loop-final-result" data-testid="loop-report-conclusion">
            <div className={longResult && !wholeResult ? 'loop-final-result-cut' : undefined}>
              <Markdown text={conclusion.answer} />
            </div>
            {longResult && (
              <button type="button" className="link-button" aria-expanded={wholeResult} onClick={() => setWholeResult((open) => !open)}>
                {t(wholeResult ? 'loop.ui.round.fewer' : 'loop.ui.round.wholeAnswer')}
              </button>
            )}
          </div>
        )}
        {/* No answer was kept: the numbers say it. */}
        {!conclusion && (
          <p className="loop-detail-goal" data-testid="loop-final-facts">
            {changes.files > 0
              ? `${t('loop.ui.report.metric.filesCount', { count: changes.files })} (+${changes.added} −${changes.removed})`
              : t('loop.ui.report.metric.noChanges')}
          </p>
        )}
      </section>
    </>
  );
}

/** Under the report of a loop that passed, always in sight: merge its work, then finish the loop. */
export const LoopFinishBar = memo(function LoopFinishBar({
  loop, report, onViewPane, onDiscard, busy = false, mergeAction = null, baseBranch, onMerge, onCloseLoop, onResolve, mergeBlocked = false, mergeNote = null,
}: {
  loop: LoopRecord;
  report: ReportData;
  onViewPane: () => void;
  /** MC-191: offered beside merging when the loop's own bot holds unmerged work. */
  onDiscard?: () => void;
  busy?: boolean;
  /** MC-203: the bot pane's merge offered for unmerged work (null: none to offer now). */
  mergeAction?: 'merge' | 'commitMerge' | null;
  baseBranch?: string;
  onMerge?: () => void;
  onCloseLoop?: () => void;
  /** MC-206: offered after a merge was refused for a conflict: the bot is asked to resolve it; the merge then steps back to 다시 병합. */
  onResolve?: () => void;
  /** MC-206: the bot is working in its pane: no merge until it is done. */
  mergeBlocked?: boolean;
  /** MC-206: why the last merge did not happen, or what happens now (the bot resolving). */
  mergeNote?: string | null;
}) {
  const { t } = useServices();
  const { review } = report;
  const open = review === 'open';
  const merges = open && mergeAction !== null && onMerge !== undefined;
  const base = baseBranch || 'main';
  const words = open ? t('loop.ui.finish.open', { base })
    : review === 'merged' ? t('loop.ui.detail.merged', { sha: (loop.mergedCommit ?? '').slice(0, 8) })
      : review === 'closed' ? t('loop.ui.detail.reviewClosed')
        : t(loop.bot ? 'loop.ui.finish.noChanges' : 'loop.ui.finish.inPlace');

  return (
    <footer className="loop-finish" data-testid="loop-detail-review" data-review={review ?? 'none'}>
      <div className="loop-finish-inner">
        <div className="loop-finish-words">
          {review !== null && review !== 'closed' && (
            <ol className="loop-finish-steps" aria-label={t('loop.ui.finish.steps')}>
              <li className={open ? 'now' : 'done'} aria-current={open ? 'step' : undefined}>
                {open ? <span className="loop-finish-number">1</span> : <Icon name="circle-check" size={14} weight={2.2} />}
                {t('loop.ui.finish.stepMerge')}
              </li>
              <li className={open ? 'later' : 'now'} aria-current={open ? undefined : 'step'}>
                <span className="loop-finish-number">2</span>
                {t('loop.ui.detail.closeLoop')}
              </li>
            </ol>
          )}
          <p className="loop-finish-text">{words}</p>
          {!open && <p className="loop-finish-text">{t('loop.ui.finish.closeNote')}</p>}
          {open && mergeNote && <p className="loop-finish-note" role="status" data-testid="loop-merge-note">{mergeNote}</p>}
        </div>
        <div className="loop-finish-actions">
          {open && onDiscard && (
            <button type="button" className="loop-btn danger" data-testid="loop-discard" disabled={busy}
              title={t('loop.ui.action.discardHelp')} onClick={onDiscard}>
              {t('loop.ui.action.discard')}
            </button>
          )}
          {open && (
            <button type="button" className={merges ? 'loop-btn' : 'loop-btn primary'} data-testid="loop-detail-review-open" onClick={onViewPane}>
              {t('loop.ui.detail.reviewOpen')}
            </button>
          )}
          {merges && (
            <button type="button" className={onResolve ? 'loop-btn' : 'loop-btn primary'} data-testid="loop-merge" data-action={mergeAction}
              disabled={busy || mergeBlocked} title={t('loop.ui.detail.mergeHelp', { base })} onClick={onMerge}>
              <Icon name="git-merge" size={14} weight={2.2} />
              <span>{t(onResolve ? 'loop.ui.detail.mergeAgain' : mergeAction === 'commitMerge' ? 'loop.ui.detail.commitMerge' : 'loop.ui.detail.merge')}</span>
            </button>
          )}
          {open && onResolve && (
            <button type="button" className="loop-btn primary" data-testid="loop-resolve" disabled={busy}
              title={t('loop.ui.detail.resolveHelp', { base })} onClick={onResolve}>
              {t('loop.ui.detail.resolve')}
            </button>
          )}
          {!open && onCloseLoop && (
            <button type="button" className="loop-btn primary" data-testid="loop-close-loop" disabled={busy}
              title={t('loop.ui.detail.closeLoopHelp')} onClick={onCloseLoop}>
              <Icon name="circle-check" size={14} weight={2.2} />
              <span>{t('loop.ui.detail.closeLoop')}</span>
            </button>
          )}
        </div>
      </div>
    </footer>
  );
});
