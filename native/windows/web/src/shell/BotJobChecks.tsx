// MC-445: a job's looks on its bot home card: the last look that went through, the times it could not look, and 확인 기록 보기 (a
// view-only disclosure; nothing runs from it). State is a small dot, never a colored edge.
import { checkDots, checkLogLine, lastCheckLine, windowLine, type JobChecks } from './botChecks';

type Translate = (key: string, subs?: Readonly<Record<string, string | number>>) => string;

export function JobChecksView({ checks, t, now = new Date() }: { checks: JobChecks; t: Translate; now?: Date }) {
  const last = lastCheckLine(checks, t, now);
  if (!last && checks.missed.length === 0) return null;
  return (
    <div className="bot-home-checks" data-testid="bot-home-checks">
      {last && <p className="bot-home-line" data-testid="bot-home-check-last">{last}</p>}
      {checks.missed.map((w) => (
        <p key={w.kind + w.to} className="bot-home-line bot-home-check-row" data-testid="bot-home-check-missed">
          <span className={'tone-dot ' + checkDots[w.kind]} aria-hidden="true" />
          <span>{windowLine(w, t, now)}</span>
        </p>
      ))}
      {checks.log.length > 0 && (
        <details className="bot-home-check-log" data-testid="bot-home-check-log">
          <summary>{t('botHome.check.history')}</summary>
          <p className="bot-home-empty">{t('botHome.check.viewOnly')}</p>
          <ul>
            {checks.log.map((entry) => (
              <li key={entry.kind + entry.at + (entry.record ?? '')} className="bot-home-check-row" data-testid="bot-home-check-entry">
                <span className={'tone-dot ' + checkDots[entry.kind]} aria-hidden="true" />
                <span>{checkLogLine(entry, t, now)}</span>
              </li>
            ))}
          </ul>
        </details>
      )}
    </div>
  );
}
