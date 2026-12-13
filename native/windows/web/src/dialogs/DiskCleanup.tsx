// GitHub #101: the disk cleanup window. The host opens it (the low-disk banner, its notification, a refused delegation); the window
// loads its rows itself (diskCleanupScan): worktrees that may go and build caches, each with its size and last use. The person
// pins what stays, picks what goes and applies once (diskCleanupApply); the window then says how much was freed and offers to
// ask the panes whose delegation was refused to try again (diskCleanupRetry).
import { useEffect, useMemo, useState } from 'react';
import { useServices } from '../app/context';
import { Icon } from '../icons/Icon';
import type { IconName } from '../icons/lucide';
import type { DialogRequest } from '../shell/types';
import { DialogLoading } from './DialogShell';
import { Sheet } from './Dialogs';
import {
  age, choosable, formatBytes, goesWithParent, initialChoice, losesWork, toRemove, type CleanupApplied, type CleanupRow, type CleanupScan,
} from './diskCleanupRules';
import './diskCleanup.css';

const kindIcon: Record<CleanupRow['kind'], IconName> = { child: 'git-branch', kept: 'git-fork', bot: 'bot', leftover: 'folder', cache: 'package' };

type Retry = { asked: number; failed: string[] };

export function DiskCleanup({ id, dialog, answer }: { id: number; dialog: Extract<DialogRequest, { type: 'diskCleanup' }>; answer: (value: unknown) => void }) {
  const { bridge, t } = useServices();
  const [scan, setScan] = useState<CleanupScan | null | 'failed'>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [applying, setApplying] = useState(false);
  const [applied, setApplied] = useState<CleanupApplied | null>(null);
  const [retry, setRetry] = useState<Retry | 'asking' | null>(null);
  const [now] = useState(() => Date.now());

  const load = () => {
    setScan(null);
    setApplied(null);
    setRetry(null);
    bridge.call<CleanupScan | null>('diskCleanupScan', {}).then((value) => {
      if (!value) { setScan('failed'); return; }
      setScan(value);
      setChosen(initialChoice(value.rows));
    }, () => setScan('failed'));
  };
  useEffect(load, [bridge]);

  const rows = scan && scan !== 'failed' ? scan.rows : [];
  const going = useMemo(() => toRemove(rows, chosen), [rows, chosen]);
  const total = going.reduce((sum, row) => sum + row.bytes, 0);
  const whole = rows.filter((row) => row.kind !== 'cache');
  const caches = rows.filter((row) => row.kind === 'cache');

  const toggle = (row: CleanupRow) => {
    if (!choosable(row)) return;
    setChosen((current) => {
      const next = new Set(current);
      if (next.has(row.id)) next.delete(row.id); else next.add(row.id);
      return next;
    });
  };
  const pin = (row: CleanupRow) => {
    const pinned = !row.pinned;
    void bridge.call('diskCleanupPin', { id: row.id, pinned }).catch(() => {});
    setScan((current) => current && current !== 'failed'
      ? { ...current, rows: current.rows.map((r) => (r.id === row.id ? { ...r, pinned, selected: pinned ? false : r.selected } : r)) }
      : current);
    if (pinned) setChosen((current) => { const next = new Set(current); next.delete(row.id); return next; });
  };
  const apply = () => {
    if (going.length === 0 || applying) return;
    setApplying(true);
    bridge.call<CleanupApplied>('diskCleanupApply', { ids: going.map((row) => row.id) }).then((value) => {
      setApplying(false);
      setApplied(value);
    }, () => setApplying(false));
  };
  const askAgain = () => {
    setRetry('asking');
    bridge.call<Retry>('diskCleanupRetry', {}).then((value) => setRetry(value), () => setRetry({ asked: 0, failed: [] }));
  };

  const free = scan && scan !== 'failed' && typeof scan.free === 'number' ? scan.free : null;
  const minimum = scan && scan !== 'failed' ? scan.minimum : 0;
  const subtitle = free === null ? undefined : t('diskCleanup.summary', { free: formatBytes(free), minimum: formatBytes(minimum) });
  const close = <button type="button" className="btn" onClick={() => answer(null)} data-autofocus={applied ? true : undefined}>{t('diskCleanup.close')}</button>;

  if (applied) {
    const enough = typeof applied.free === 'number' && applied.free >= applied.minimum;
    return (
      <Sheet id={id} width={560} label={dialog.title} title={dialog.title} icon={<Icon name="circle-check" size={16} />} onCancel={() => answer(null)}
        buttons={<>
          <button type="button" className="btn" onClick={load}>{t('diskCleanup.again')}</button>
          {applied.retry > 0 && retry === null && <button type="button" className="btn primary" onClick={askAgain}>{t('diskCleanup.retry')}</button>}
          {close}
        </>}>
        <div className="disk-cleanup-result" data-testid="disk-cleanup-result">
          <p className="dialog-message">{t('diskCleanup.done', {
            size: formatBytes(applied.freed), free: typeof applied.free === 'number' ? formatBytes(applied.free) : '—',
          })}</p>
          {!enough && typeof applied.free === 'number' && <p className="dialog-message disk-cleanup-warning">{t('diskCleanup.stillLow', { minimum: formatBytes(applied.minimum) })}</p>}
          {applied.failed.length > 0 && (
            <div className="disk-cleanup-failed">
              <p className="dialog-message">{t('diskCleanup.failed', { count: applied.failed.length })}</p>
              <ul>{applied.failed.map((f) => <li key={f.id}><strong>{f.title}</strong> · {f.reason}</li>)}</ul>
            </div>
          )}
          {applied.retry > 0 && retry === null && <p className="dialog-message">{t('diskCleanup.retryQuestion', { count: applied.retry })}</p>}
          {retry === 'asking' && <p className="dialog-message quiet">{t('dialog.loading')}</p>}
          {retry && retry !== 'asking' && (
            <p className="dialog-message">{t('diskCleanup.retried', { count: retry.asked })}{retry.failed.length > 0 ? ` · ${retry.failed.join('; ')}` : ''}</p>
          )}
        </div>
      </Sheet>
    );
  }

  return (
    <Sheet id={id} width={720} label={dialog.title} title={dialog.title} subtitle={subtitle} icon={<Icon name="trash" size={16} />} onCancel={() => answer(null)}
      status={scan && scan !== 'failed' && rows.length > 0
        ? <span data-testid="disk-cleanup-total">{t('diskCleanup.selected', { count: going.length, size: formatBytes(total) })}</span>
        : undefined}
      buttons={<>
        {close}
        <button type="button" className={'btn ' + (losesWork(going) ? 'danger' : 'primary')} disabled={going.length === 0 || applying} onClick={apply} data-testid="disk-cleanup-apply">
          {applying ? t('diskCleanup.applying') : t('diskCleanup.apply')}
        </button>
      </>}>
      {scan === null ? <DialogLoading rows={4} />
        : scan === 'failed' || !scan.available ? <p className="dialog-message">{t('diskCleanup.error.unavailable')}</p>
        : rows.length === 0 ? <p className="dialog-message">{t('diskCleanup.empty')}</p>
        : (
          <div className="disk-cleanup" data-testid="disk-cleanup">
            {losesWork(going) && <p className="dialog-message disk-cleanup-warning" role="alert">{t('diskCleanup.losesWork')}</p>}
            {whole.length > 0 && <h3 className="disk-cleanup-heading">{t('diskCleanup.worktrees')}</h3>}
            {whole.map((row) => <Row key={row.id} row={row} chosen={chosen} now={now} toggle={toggle} pin={pin} />)}
            {caches.length > 0 && <h3 className="disk-cleanup-heading">{t('diskCleanup.caches')}</h3>}
            {caches.map((row) => <Row key={row.id} row={row} chosen={chosen} now={now} toggle={toggle} pin={pin} />)}
          </div>
        )}
    </Sheet>
  );
}

function Row({ row, chosen, now, toggle, pin }: {
  row: CleanupRow; chosen: ReadonlySet<string>; now: number; toggle: (row: CleanupRow) => void; pin: (row: CleanupRow) => void;
}) {
  const { t } = useServices();
  const withParent = goesWithParent(row, chosen);
  const checked = withParent || (chosen.has(row.id) && choosable(row));
  const used = age(row.lastUsed, now);
  const detail = row.kind === 'child' && row.detail ? t('diskCleanup.state.' + row.detail) : row.detail;
  return (
    <div className={'disk-cleanup-row' + (row.pinned ? ' pinned' : '')} data-testid={'disk-cleanup-row-' + row.id}>
      <input type="checkbox" checked={checked} disabled={!choosable(row) || withParent} onChange={() => toggle(row)} aria-label={row.title} />
      <Icon name={kindIcon[row.kind]} size={14} />
      <div className="text">
        <span className="title">
          <strong>{row.title}</strong>
          <span className="disk-cleanup-chip">{t('diskCleanup.kind.' + row.kind)}</span>
          {row.uncommitted && <span className="disk-cleanup-chip tone-warn">{t('diskCleanup.flag.uncommitted')}</span>}
          {row.unmerged && <span className="disk-cleanup-chip tone-warn">{t('diskCleanup.flag.unmerged')}</span>}
          {row.busy && <span className="disk-cleanup-chip tone-busy">{t('diskCleanup.flag.busy')}</span>}
        </span>
        <span className="quiet small" title={row.path}>
          {[detail, used ? t('diskCleanup.lastUsed', { when: t(used.key, { count: used.count }) }) : '', withParent ? t('diskCleanup.withWorktree') : '']
            .filter(Boolean).join(' · ')}
        </span>
      </div>
      <span className="disk-cleanup-size">{formatBytes(row.bytes)}</span>
      <button type="button" className={'btn icon small' + (row.pinned ? ' active' : '')} aria-pressed={row.pinned}
        title={row.pinned ? t('diskCleanup.unpin') : t('diskCleanup.pin')} aria-label={row.pinned ? t('diskCleanup.unpin') : t('diskCleanup.pin')}
        onClick={() => pin(row)} data-testid={'disk-cleanup-pin-' + row.id}>
        <Icon name="pin" size={13} fill={row.pinned} />
      </button>
    </div>
  );
}
