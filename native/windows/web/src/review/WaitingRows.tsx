// The same decisions in Work status and Review. Only the expanded pane fetches its current card.
import { useLayoutEffect, useRef, useState } from 'react';
import { workText } from '@mobile/api/my-work';
import { useServices, useStoreSelector } from '../app/context';
import { closeLoopDetail } from '../loops/events';
import { Cards } from '../cards/Cards';
import { Icon } from '../icons/Icon';
import { openNotices } from '../shell/ReportBox';
import { useCall } from '../shell/parts';
import type { PaneInfo } from '../shell/types';
import { decisionCounts, selectedWaiting } from './waiting';
import './waiting.css';

export function BotApprovals({ close }: { close?: () => void }) {
  const { t } = useServices();
  const count = useStoreSelector((state) => state.shell?.automationApprovals ?? 0);
  if (count === 0) return null;
  return (
    <button className="work-link" type="button" data-testid="work-bot-approvals" onClick={() => { close?.(); openNotices(); }}>
      <Icon name="shield" size={14} />{workText(t).bots(count)}
    </button>
  );
}

export function WaitingRows({ panes, onGone, close }: { panes: readonly PaneInfo[]; onGone?: () => void; close?: () => void }) {
  const { t } = useServices();
  const text = workText(t);
  const call = useCall();
  const workspaces = useStoreSelector((state) => state.snapshot?.workspaces);
  const [selected, select] = useState<{ id: string; requestId?: string } | null>(null);
  const chosen = selectedWaiting(panes, selected);
  const list = useRef<HTMLDivElement>(null);
  // Both shell and card pushes can retire a decision first. Restore neutral focus only when it was lost.
  const gone = () => {
    select(null);
    if (document.activeElement !== document.body) return;
    if (onGone) onGone();
    else list.current?.focus({ preventScroll: true });
  };
  useLayoutEffect(() => {
    if (selected && !chosen) gone();
  });
  return (
    <div ref={list} tabIndex={-1} className="decision-list" aria-label={t('review.waiting')} role="group">
      {panes.map((pane) => {
        const go = () => { close?.(); closeLoopDetail(); call('hideDashboard'); call('selectSession', { id: pane.id }); };
        const expanded = !pane.pendingRepoConfig && chosen?.id === pane.id;
        const place = [workspaces?.find((w) => w.id === pane.workspaceId)?.name, pane.agentLabel || pane.provider].filter(Boolean).join(' · ');
        const open = t('tooltip.dashboard.openPane', { title: pane.title });
        return (
          <div key={pane.id} className="decision-row" data-pane-id={pane.id}>
            <button type="button" className="review-decision" aria-expanded={pane.pendingRepoConfig ? undefined : expanded}
              onClick={pane.pendingRepoConfig ? go : () => select(expanded ? null : { id: pane.id, requestId: pane.pendingRequestId })}>
              <Icon name={pane.pendingRepoConfig ? 'folder' : expanded ? 'chevron-down' : 'chevron-right'} size={14} />
              <span className="decision-source"><strong>{pane.title}</strong>{place && <small>{place}</small>}</span>
              <span className="decision-count">{pane.pendingRepoConfig ? t('repoConfig.title') : text.breakdown(decisionCounts(pane))}</span>
            </button>
            {expanded && <Cards paneId={pane.id} requestOnly={{ id: pane.pendingRequestId, onGone: gone }} />}
            <button type="button" className="icon-button decision-open" title={open} aria-label={open}
              onClick={go}>
              <Icon name="square-arrow-out-up-right" size={14} />
            </button>
          </div>
        );
      })}
    </div>
  );
}
