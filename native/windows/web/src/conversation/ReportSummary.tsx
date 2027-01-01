import { useState } from 'react';
import type { RequestSource } from '../store/models';
import { useServices } from '../app/context';
import { NoticeChip } from './NoticeChip';
import { reportInput, type ReportSummary } from './reports';

export function ReportCard({ reports, open, onToggle }: { reports: ReportSummary; open?: boolean; onToggle?: () => void }) {
  const { t } = useServices();
  const { latest, history } = reports;
  const waiting = latest.filter((notice) => notice.outcome === 'waitingForPermission').length;
  const failed = latest.filter((notice) => notice.outcome === 'failedToStart').length;
  const unreported = latest.filter((notice) => notice.outcome === 'endedWithoutReport').length;
  const [localOpen, setLocalOpen] = useState(false);
  const expanded = open ?? localOpen;
  const numbers = new Map(latest.map((child, index) => [child.childId, index + 1]));
  return (
    <section className="report-summary">
      <strong>{t('queue.notice.summary', { children: latest.length, count: history.length })}</strong>
      {(waiting + failed + unreported > 0) && (
        <div className="report-attention">
          {waiting > 0 && <strong>{t('queue.notice.waitingCount', { count: waiting })}</strong>}
          {failed > 0 && <strong className="report-failed">{t('queue.notice.failedCount', { count: failed })}</strong>}
          {unreported > 0 && <strong>{t('queue.notice.unreportedCount', { count: unreported })}</strong>}
        </div>
      )}
      <div className="user-notices">
        {latest.map((notice, index) => <NoticeChip key={notice.childId} notice={notice} number={index + 1} />)}
      </div>
      <details open={expanded}>
        <summary onClick={(event) => {
          event.preventDefault();
          if (onToggle) onToggle();
          else setLocalOpen(!expanded);
        }}>
          {expanded ? t('queue.notice.closeHistory') : t('queue.notice.history', { count: history.length })}
        </summary>
        {expanded && <ol>{history.map((notice, index) => (
          <li key={index}>
            <NoticeChip notice={notice} number={numbers.get(notice.childId)} />
            <details><summary>{t('queue.notice.original')}</summary><p>{notice.raw}</p></details>
          </li>
        ))}</ol>}
      </details>
    </section>
  );
}

/** Keep the actual prompt readable when the host prepends held pointers. */
export function ReportInput({ text, source, attached }: { text: string; source?: RequestSource; attached?: boolean }) {
  const { t } = useServices();
  const { notices, rest } = reportInput(text, source);
  if (attached && !rest.trim()) return <>{t('queue.attachmentsOnly')}</>;
  return <>{rest || (notices.length ? t('graph.block.delegationNotice') : text)}</>;
}
