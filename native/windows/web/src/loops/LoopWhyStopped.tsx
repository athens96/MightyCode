// MC-274: the why-it-stopped card of a loop that failed or was stopped: what stopped it in a sentence naming the criterion, its command
// and folder; the details (command, folder, exit code, the end of the output); and what to do about it. Uniform 1px border, the
// status as a small dot with text (.claude/rules/ui-cards.md).
import { memo } from 'react';
import { useServices } from '../app/context';
import { Icon } from '../icons/Icon';
import { openLoopCreateEvent, type OpenLoopCreateDetail } from './events';
import { sanitizeDisplayText, stateChip, stopReasonWords } from './model';
import { causeWords, folderWords, whyStopped } from './stopDetail';
import type { LoopRecord } from './types';

/** Opens the create sheet in the loop's workspace with its goal, so the person fixes the criteria and starts again. */
export function restartLoopFrom(loop: Pick<LoopRecord, 'workspaceId' | 'goal'>) {
  window.dispatchEvent(new CustomEvent<OpenLoopCreateDetail>(openLoopCreateEvent, {
    detail: { workspaceId: loop.workspaceId, goal: loop.goal, fromComposer: false },
  }));
}

export const LoopWhyStopped = memo(function LoopWhyStopped({ loop, canRestart = true }: {
  loop: LoopRecord;
  canRestart?: boolean;
}) {
  const { t } = useServices();
  const why = whyStopped(loop, t);
  if (!why) return null;
  const chip = stateChip(loop, t);
  return (
    <article className="loop-report-card loop-why-card" data-testid="loop-why-stopped" aria-label={t('loop.ui.why.title')}>
      <div className="loop-report-card-head">
        <Icon name="circle-question-mark" size={14} weight={2} className="loop-report-card-icon" />
        <h3 className="loop-report-card-title">{t('loop.ui.why.title')}</h3>
        <span className="spacer" />
        <span className="loop-why-status">
          <span className={'loop-dot tone-' + chip.tone} aria-hidden="true" />
          <span>{stopReasonWords(why.reason, t) || chip.label}</span>
        </span>
      </div>
      {why.sentences.map((sentence, index) => (
        <p key={index} className="loop-why-sentence" data-testid="loop-why-sentence">{sanitizeDisplayText(sentence)}</p>
      ))}

      {why.criteria.map((c) => (
        <section key={c.id} className="loop-why-criterion" data-testid="loop-why-criterion">
          <div className="loop-why-criterion-title">{sanitizeDisplayText(c.title)}</div>
          <dl className="loop-why-facts">
            {c.command && (
              <>
                <dt>{t('loop.ui.why.command')}</dt>
                <dd className="mono">{sanitizeDisplayText(c.command)}</dd>
              </>
            )}
            <dt>{t('loop.ui.why.folderLabel')}</dt>
            <dd>{folderWords(c.cwd, t)}</dd>
            {c.timedOut
              ? (
                <>
                  <dt>{t('loop.ui.why.ended')}</dt>
                  <dd>{causeWords(c, t)}</dd>
                </>
              )
              : c.exitCode !== undefined && c.exitCode !== null && (
                <>
                  <dt>{t('loop.ui.why.exitCode')}</dt>
                  <dd className="mono">{c.exitCode}</dd>
                </>
              )}
            {c.said && (
              <>
                <dt>{t('loop.ui.why.said')}</dt>
                <dd className="mono">{sanitizeDisplayText(c.said)}</dd>
              </>
            )}
          </dl>
          {c.output && (
            <details className="loop-why-output">
              <summary>{t('loop.ui.why.output')}</summary>
              <pre className="mono">{sanitizeDisplayText(c.output)}</pre>
            </details>
          )}
        </section>
      ))}

      {(why.command || why.output) && (
        <section className="loop-why-criterion" data-testid="loop-why-setup">
          {why.command && (
            <dl className="loop-why-facts">
              <dt>{t('loop.ui.why.command')}</dt>
              <dd className="mono">{sanitizeDisplayText(why.command)}</dd>
            </dl>
          )}
          {why.output && (
            <details className="loop-why-output">
              <summary>{t('loop.ui.why.output')}</summary>
              <pre className="mono">{sanitizeDisplayText(why.output)}</pre>
            </details>
          )}
        </section>
      )}

      {why.fixes.length > 0 && (
        <div className="loop-why-fixes">
          <div className="loop-why-fixes-title">{t('loop.ui.why.fixTitle')}</div>
          <ul>
            {why.fixes.map((fix) => <li key={fix}>{fix}</li>)}
          </ul>
          {why.offersRestart && canRestart && loop.workspaceId && (
            <div className="loop-why-actions">
              <button type="button" className="loop-btn" data-testid="loop-why-restart" title={t('loop.ui.why.restartHelp')}
                onClick={() => restartLoopFrom(loop)}>
                <Icon name="refresh-cw" size={12} weight={2} />
                <span>{t('loop.ui.why.restart')}</span>
              </button>
            </div>
          )}
        </div>
      )}
    </article>
  );
});
