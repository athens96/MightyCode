// MC-141: the top of a running loop's detail: the stage it is at, what it does, why now, active plan step, and each check as it goes.
import { memo } from 'react';
import { useServices } from '../app/context';
import { StatusGlyph } from '../shell/parts';
import {
  failedCriterionLabel, formatDurationMs, formatElapsed, loopStages, progressShown, progressWords, sanitizeDisplayText, sinceMs,
} from './model';
import { planDone, type LoopRound } from './rounds';
import type { LoopRecord } from './types';
import { useNow } from './useNow';
import './loops.css';

const marks: Readonly<Record<string, string>> = { waiting: '◌', passed: '✓', failed: '✗' };

export const LoopProgressCard = memo(function LoopProgressCard({
  loop,
  liveRound = null,
  whyNow = '',
  onOpenBot,
}: {
  loop: LoopRecord;
  liveRound?: LoopRound | null;
  whyNow?: string;
  onOpenBot: () => void;
}) {
  const { t } = useServices();
  const progress = loop.progress;
  const now = useNow(progressShown(loop) && !!progress, 1000);
  const words = progressWords(loop, t);
  if (!progress || !words) return null;
  const elapsed = sinceMs(progress.since, now);
  const plan = planDone(liveRound);
  const activeStep = liveRound?.plan.find((s) => s.status === 'in_progress')
    ?? liveRound?.plan.find((s) => s.status === 'pending');
  return (
    <section className="loop-progress" data-testid="loop-progress" aria-label={t('loop.ui.progress.title')}>
      <ol className="loop-stages" data-testid="loop-stages">
        {loopStages(loop).map(({ stage, at }) => (
          <li key={stage} className={'loop-stage ' + at} data-testid={'loop-stage-' + stage} aria-current={at === 'now' ? 'step' : undefined}>
            {at === 'done' && <span aria-hidden="true">✓</span>}
            {t(`loop.ui.stage.${stage}`)}
          </li>
        ))}
      </ol>
      <div className="loop-progress-head">
        <StatusGlyph tone="run" size={16} />
        <span className="loop-progress-words" role="status" data-testid="loop-progress-words">{words}</span>
        {elapsed !== null && <span className="loop-progress-time" data-testid="loop-progress-time">{t('loop.ui.progress.for', { time: formatElapsed(elapsed, t) })}</span>}
        <span className="spacer" />
        <button type="button" className="link-button" onClick={onOpenBot}>{t('loop.ui.progress.openBot')} →</button>
      </div>
      {whyNow && (
        <div className="loop-progress-why" data-testid="loop-progress-why">
          <span className="loop-progress-why-label">{t('loop.ui.progress.whyLabel')}</span>
          <span className="loop-progress-why-text">{sanitizeDisplayText(whyNow)}</span>
        </div>
      )}
      {activeStep && (
        <div className="loop-progress-step" data-testid="loop-progress-step">
          <span className="loop-progress-why-label">{t('loop.ui.progress.activeStep')}</span>
          <span className="loop-progress-why-text">{sanitizeDisplayText(activeStep.text)}</span>
          {plan.all > 0 && <span className="loop-iteration-meta mono">{plan.done}/{plan.all}</span>}
        </div>
      )}
      {(progress.checks ?? []).length > 0 && (
        <ul className="loop-progress-checks">
          {(progress.checks ?? []).map((check) => {
            const running = check.state === 'running';
            const ms = running ? sinceMs(check.startedAt, now) : null;
            const time = ms !== null ? formatElapsed(ms, t) : formatDurationMs(check.durationMs) ?? '';
            const safeLine = check.line ? sanitizeDisplayText(check.line) : '';
            const safeSummary = check.summary ? sanitizeDisplayText(check.summary) : '';
            return (
              <li key={check.id} className={'loop-progress-check ' + check.state} data-testid="loop-progress-check">
                {running ? <StatusGlyph tone="run" size={12} /> : <span className="loop-progress-mark" aria-hidden="true">{marks[check.state] ?? '◌'}</span>}
                <span className="loop-progress-name">{failedCriterionLabel(check.id, loop.criteria)}</span>
                <span className="loop-progress-state">{t(`loop.ui.progress.state.${check.state}`)}</span>
                {time && <span className="loop-progress-time">{time}</span>}
                {running && safeLine && <span className="loop-progress-line mono" data-testid="loop-progress-line" title={safeLine}>{safeLine}</span>}
                {check.state === 'failed' && safeSummary && <span className="loop-progress-line" title={safeSummary}>{safeSummary}</span>}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
});
