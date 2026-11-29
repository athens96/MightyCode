// MC-141: the top of a running loop's detail: the stage it is at, what it does and for how long, and each check of the round as it goes.
import { useServices } from '../app/context';
import { StatusGlyph } from '../shell/parts';
import {
  failedCriterionLabel, formatDurationMs, formatElapsed, loopStages, progressWords, sinceMs,
} from './model';
import type { LoopRecord } from './types';
import { useNow } from './useNow';
import './loops.css';

const marks: Readonly<Record<string, string>> = { waiting: '◌', passed: '✓', failed: '✗' };

export function LoopProgressCard({ loop, onOpenBot }: { loop: LoopRecord; onOpenBot: () => void }) {
  const { t } = useServices();
  const progress = loop.progress;
  const now = useNow(loop.state === 'running' && !!progress, 1000);
  const words = progressWords(loop, t);
  if (!progress || !words) return null;
  const elapsed = sinceMs(progress.since, now);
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
      {(progress.checks ?? []).length > 0 && (
        <ul className="loop-progress-checks">
          {(progress.checks ?? []).map((check) => {
            const running = check.state === 'running';
            const ms = running ? sinceMs(check.startedAt, now) : null;
            const time = ms !== null ? formatElapsed(ms, t) : formatDurationMs(check.durationMs) ?? '';
            return (
              <li key={check.id} className={'loop-progress-check ' + check.state} data-testid="loop-progress-check">
                {running ? <StatusGlyph tone="run" size={12} /> : <span className="loop-progress-mark" aria-hidden="true">{marks[check.state] ?? '◌'}</span>}
                <span className="loop-progress-name">{failedCriterionLabel(check.id, loop.criteria)}</span>
                <span className="loop-progress-state">{t(`loop.ui.progress.state.${check.state}`)}</span>
                {time && <span className="loop-progress-time">{time}</span>}
                {running && check.line && <span className="loop-progress-line mono" data-testid="loop-progress-line" title={check.line}>{check.line}</span>}
                {check.state === 'failed' && check.summary && <span className="loop-progress-line" title={check.summary}>{check.summary}</span>}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
