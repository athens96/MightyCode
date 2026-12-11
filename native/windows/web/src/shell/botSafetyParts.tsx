// MC-179: shared UI pieces for bot safety — non-Git folder snapshot diffs & one-click revert, and read-only Dry Run preview results.
// Uniform 4-sided borders on every card; status is shown with a small dot (.tone-dot) and a text chip, never a colored left edge.
import { useServices } from '../app/context';
import { Icon } from '../icons/Icon';
import {
  snapshotSkipText, snapshotStatusKey, snapshotStatusTone,
  type DryRunResult, type FolderSnapshotSummary,
} from './botHomeRules';
import './botSafety.css';

/** Non-Git folder changes recorded for a bot run, with one-click "변경 전으로 되돌리기". */
export function SnapshotChangesBox({
  snapshot,
  busy = false,
  onRevert,
  testIdPrefix = 'bot-snapshot',
}: {
  snapshot: FolderSnapshotSummary;
  busy?: boolean;
  onRevert?: (snapshotId: string) => void;
  testIdPrefix?: string;
}) {
  const { t } = useServices();
  const skipText = snapshotSkipText(snapshot, t);
  if (skipText) {
    return (
      <div className="bot-snapshot-box" data-testid={`${testIdPrefix}-skipped`}>
        <div className="bot-snapshot-head">
          <span className="tone-dot dot-wait" aria-hidden="true" />
          <span className="bot-snapshot-skip-text">{skipText}</span>
        </div>
      </div>
    );
  }
  const notCovered = (
    <NotCoveredSection paths={snapshot.notCovered ?? []} more={snapshot.notCoveredMore ?? 0} testIdPrefix={testIdPrefix} />
  );
  const hasNotCovered = (snapshot.notCovered?.length ?? 0) > 0 || (snapshot.notCoveredMore ?? 0) > 0;
  if (snapshot.changes.length === 0) {
    return hasNotCovered ? <div className="bot-snapshot-box" data-testid={`${testIdPrefix}-not-covered-only`}>{notCovered}</div> : null;
  }
  const total = snapshot.changes.length + (snapshot.more ?? 0);
  return (
    <div className="bot-snapshot-box" data-testid={`${testIdPrefix}-changes`}>
      <div className="bot-snapshot-head">
        <span className={'tone-dot ' + (snapshot.revertedAt ? 'dot-done' : 'dot-idle')} aria-hidden="true" />
        <span className="bot-snapshot-title">{t('bot.snapshot.changedFiles', { count: total })}</span>
        <span className="spacer" />
        {snapshot.revertedAt && (
          <span className="bot-snapshot-chip tone-reverted" data-testid={`${testIdPrefix}-reverted`}>
            {t('bot.snapshot.revertedChip')}
          </span>
        )}
      </div>
      <ul className="bot-snapshot-list">
        {snapshot.changes.map((c, idx) => (
          <li key={`${c.status}:${c.oldPath ?? ''}:${c.path}:${idx}`} className="bot-snapshot-item">
            <span className={'bot-snapshot-chip tone-' + snapshotStatusTone(c.status)}>
              {t(snapshotStatusKey(c.status))}
            </span>
            <code className="bot-snapshot-path">
              {c.oldPath ? `${c.oldPath} → ${c.path}` : c.path}
            </code>
          </li>
        ))}
        {(snapshot.more ?? 0) > 0 && (
          <li className="bot-snapshot-more">{t('bot.snapshot.moreFiles', { count: snapshot.more ?? 0 })}</li>
        )}
      </ul>
      {notCovered}
      {!snapshot.revertedAt && onRevert && (
        <div className="bot-snapshot-actions">
          <button
            type="button"
            className="btn"
            disabled={busy}
            data-testid={`${testIdPrefix}-revert`}
            onClick={() => onRevert(snapshot.id)}
          >
            {busy ? t('bot.snapshot.reverting') : t('bot.snapshot.revert')}
          </button>
        </div>
      )}
    </div>
  );
}

/** MC-323: what the snapshot could not see (unreadable files, symlinks, ...), so a revert does not restore it. Nothing when empty. */
function NotCoveredSection({ paths, more, testIdPrefix }: { paths: readonly string[]; more: number; testIdPrefix: string }) {
  const { t } = useServices();
  if (paths.length === 0 && more <= 0) return null;
  return (
    <div className="bot-snapshot-section" data-testid={`${testIdPrefix}-not-covered`} title={t('bot.snapshot.notCoveredHelp')}>
      <div className="bot-snapshot-head">
        <span className="tone-dot dot-wait" aria-hidden="true" />
        <span className="bot-snapshot-title">{t('bot.snapshot.notCovered')}</span>
      </div>
      <ul className="bot-snapshot-list">
        {paths.map((path, idx) => (
          <li key={`${path}:${idx}`} className="bot-snapshot-item">
            <code className="bot-snapshot-path">{path}</code>
          </li>
        ))}
        {more > 0 && <li className="bot-snapshot-more">{t('bot.snapshot.moreFiles', { count: more })}</li>}
      </ul>
    </div>
  );
}

/** Read-only Dry Run preview result card with one-click switch to real execution or turning on the schedule. */
export function DryRunResultCard({
  result,
  busy = false,
  enableLabel,
  onExecute,
  onEnableSchedule,
  onDismiss,
  testIdPrefix = 'bot-dry-run',
}: {
  result: DryRunResult;
  busy?: boolean;
  enableLabel?: string | null;
  onExecute?: () => void;
  onEnableSchedule?: () => void;
  onDismiss?: () => void;
  testIdPrefix?: string;
}) {
  const { t } = useServices();
  const meta = [
    result.model ?? '',
    typeof result.costUsd === 'number' ? '$' + result.costUsd.toFixed(2) : '',
  ].filter(Boolean).join(' · ');

  return (
    <article className="bot-dry-run-card" data-testid={`${testIdPrefix}-result`}>
      <div className="bot-dry-run-head">
        <span className={'tone-dot ' + (result.writeBlocked || result.sandboxed === false ? 'dot-wait' : 'dot-done')} aria-hidden="true" />
        <span className="bot-snapshot-chip tone-preview">{t('bot.dryRun.badge')}</span>
        {result.sandboxed === false && (
          <span className="bot-snapshot-chip tone-mod" data-testid={`${testIdPrefix}-no-sandbox`}>
            {t('bot.dryRun.noOsSandboxChip')}
          </span>
        )}
        {result.jobName && <b>{result.jobName}</b>}
        {meta && <span className="bot-dry-run-meta">{meta}</span>}
        <span className="spacer" />
        {onDismiss && (
          <button
            type="button"
            className="icon-button"
            title={t('common.close')}
            aria-label={t('common.close')}
            data-testid={`${testIdPrefix}-dismiss`}
            onClick={onDismiss}
          >
            <Icon name="x" size={12} />
          </button>
        )}
      </div>
      {result.sandboxed === false && (
        <p className="bot-dry-run-warn" data-testid={`${testIdPrefix}-no-sandbox-note`}>
          <span className="tone-dot dot-wait" aria-hidden="true" />
          <span>{t('bot.dryRun.noOsSandboxNote')}</span>
        </p>
      )}
      {result.writeBlocked ? (
        <p className="bot-dry-run-warn" role="alert" data-testid={`${testIdPrefix}-write-blocked`}>
          <span className="tone-dot dot-wait" aria-hidden="true" />
          <span>
            {result.sandboxed && !result.reverted
              ? t('bot.dryRun.externalChangesNote', { count: result.blockedPaths?.length ?? 0 })
              : t('bot.dryRun.writeBlockedNote', { count: result.blockedPaths?.length ?? 0 })}
          </span>
        </p>
      ) : (
        <p className="bot-dry-run-note">{t('bot.dryRun.readOnlyNote')}</p>
      )}
      {result.summary && <p className="bot-dry-run-summary">{result.summary}</p>}
      {result.plan.length > 0 && (
        <div className="bot-dry-run-section">
          <div className="bot-dry-run-label">{t('bot.dryRun.planTitle')}</div>
          <ol className="bot-dry-run-plan">
            {result.plan.map((step, i) => <li key={i}>{step}</li>)}
          </ol>
        </div>
      )}
      <div className="bot-dry-run-section">
        <div className="bot-dry-run-label">{t('bot.dryRun.changesTitle')}</div>
        {result.expectedChanges.length === 0 ? (
          <p className="bot-dry-run-empty">{t('bot.dryRun.noChanges')}</p>
        ) : (
          <ul className="bot-snapshot-list">
            {result.expectedChanges.map((c, idx) => (
              <li key={`${c.action}:${c.fromPath ?? ''}:${c.path}:${idx}`} className="bot-snapshot-item">
                <span className={'bot-snapshot-chip tone-' + snapshotStatusTone(c.action)}>
                  {t(snapshotStatusKey(c.action))}
                </span>
                <div className="bot-dry-run-change-text">
                  <code className="bot-snapshot-path">{c.fromPath ? `${c.fromPath} → ${c.path}` : c.path}</code>
                  {c.detail && <span className="bot-dry-run-detail">{c.detail}</span>}
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>
      {(onExecute || (onEnableSchedule && enableLabel)) && (
        <div className="bot-dry-run-actions">
          {onExecute && (
            <button
              type="button"
              className="btn primary"
              disabled={busy}
              data-testid={`${testIdPrefix}-execute`}
              onClick={onExecute}
            >
              {t('bot.dryRun.runForReal')}
            </button>
          )}
          {onEnableSchedule && enableLabel && (
            <button
              type="button"
              className="btn"
              disabled={busy}
              data-testid={`${testIdPrefix}-enable`}
              onClick={onEnableSchedule}
            >
              {enableLabel}
            </button>
          )}
        </div>
      )}
    </article>
  );
}
