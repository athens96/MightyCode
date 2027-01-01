// The same decisions in Work status and Review. Only the expanded pane fetches its current card.
import { useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react';
import { workText } from '@mobile/api/my-work';
import { useServices, useStoreSelector } from '../app/context';
import { closeLoopDetail } from '../loops/events';
import { decisionId, firstDecision, type Decision } from '../cards/decision';
import type { Translate } from '../i18n/locale';
import { Cards } from '../cards/Cards';
import { Icon } from '../icons/Icon';
import { openNotices } from '../shell/ReportBox';
import { useCall } from '../shell/parts';
import type { PaneInfo } from '../shell/types';
import { decisionCounts, desktopWork, selectedWaiting } from './waiting';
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

function details(card: Decision, t: Translate) {
  switch (card.kind) {
    case 'permission':
      return { target: card.path || card.headline || card.summary || card.fields[0]?.value || card.tool,
        impact: card.cannotAllow || card.onceOnly, reason: card.reason };
    case 'questionnaire':
      return { target: card.questions[0]?.question, impact: t('review.answerEffect') };
    case 'plan':
      return { target: card.plan.trim().split('\n', 1)[0] || t('plan.card.title'), impact: t('plan.card.hint') };
    case 'antigravity':
      return { target: card.actions.map((action) => action.target || action.heading).join(' · '),
        impact: t('antigravity.permission.scopeNote'), reason: card.reason };
  }
}

function Preview({ pane, expanded }: { pane: PaneInfo; expanded: boolean }) {
  const { t } = useServices();
  const card = useStoreSelector((state) => firstDecision(state.cards[pane.id]));
  const receivedAt = useStoreSelector((state) => state.permissions[pane.id]?.find((item) =>
    item.runId === pane.id && item.id === pane.pendingRequestId)?.receivedAt);
  const received = receivedAt ? Date.parse(receivedAt) : NaN;
  // The fallback belongs only to this mounted request, never the age of its pane.
  const [seen] = useState(() => new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }));
  if (pane.pendingRepoConfig) return <small>{t('review.folder')}</small>;
  if (!pane.pendingRequestId) return pane.wait ? <small>{pane.wait}</small> : null;
  const info = card && decisionId(card) === pane.pendingRequestId ? details(card, t) : null;
  return <>
    {!info && pane.wait && <small>{pane.wait}</small>}
    {!expanded && info?.target && <small title={info.target}>{info.target}</small>}
    {!expanded && info?.impact && <small title={info.impact}>{info.impact}</small>}
    <small>{Number.isFinite(received)
      ? t('review.received', { time: new Date(received).toLocaleString([], { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' }) })
      : t('review.seen', { time: seen })}</small>
  </>;
}

// The selected row initially contains only the loading message. Reveal the
// full detail after the host returns, without moving keyboard focus.
function revealDecision(heading: HTMLDivElement | null) {
  const detail = heading?.closest('.decision-detail');
  if (!detail || document.activeElement !== detail) return;
  detail.scrollIntoView?.({ block: 'start' });

  // If Review stacks the columns while the detail still has neutral focus,
  // keep it visible. A scroll or focus change leaves positioning to the user.
  const area = detail.closest('.review-waiting');
  const row = detail.closest('.decision-row');
  if (!area || !row || typeof ResizeObserver === 'undefined' || getComputedStyle(row).display !== 'contents') return;
  const observer = new ResizeObserver(() => {
    if (getComputedStyle(row).display === 'contents') return;
    observer.disconnect();
    if (document.activeElement !== detail) return;
    const bounds = area.getBoundingClientRect();
    const box = detail.getBoundingClientRect();
    if (box.bottom > bounds.bottom) area.scrollTop += Math.min(box.top - bounds.top, box.bottom - bounds.bottom);
  });
  const stop = () => observer.disconnect();
  observer.observe(area);
  area.addEventListener('scroll', stop, true);
  detail.addEventListener('blur', stop);
  return () => {
    stop();
    area.removeEventListener('scroll', stop, true);
    detail.removeEventListener('blur', stop);
  };
}

// Defer returns focus to its row before the Enter key is released.
function preventRepeat(event: KeyboardEvent<HTMLButtonElement>) {
  if (event.key === 'Enter' && event.repeat) event.preventDefault();
}

function rowKey(pane: PaneInfo) {
  return JSON.stringify([pane.id, pane.pendingRequestId, !!pane.pendingRepoConfig]);
}

export function WaitingRows({ panes, onGone, close }: { panes: readonly PaneInfo[]; onGone?: () => void; close?: () => void }) {
  const { t, store } = useServices();
  const text = workText(t);
  const call = useCall();
  const workspaces = useStoreSelector((state) => state.shell?.workspaces ?? state.snapshot?.workspaces);
  const [selected, select] = useState<{ id: string; requestId?: string } | null>(null);
  const [held, setHeld] = useState<string[]>([]);
  const chosen = selectedWaiting(panes, selected);
  const detail = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement | null>(null);
  const place = (pane: PaneInfo) => [workspaces?.find((w) => w.id === pane.workspaceId)?.name, pane.agentLabel || pane.provider].filter(Boolean).join(' · ');
  useLayoutEffect(() => {
    const live = held.filter((key) => panes.some((pane) => rowKey(pane) === key));
    if (live.length !== held.length) setHeld(live);
  }, [held, panes]);
  useLayoutEffect(() => {
    if (!selected) return;
    detail.current?.focus({ preventScroll: true });
    detail.current?.scrollIntoView?.({ block: 'nearest' });
  }, [selected]);
  const list = useRef<HTMLDivElement>(null);
  // Both shell and card pushes can retire a decision first. Restore neutral focus only when it was lost.
  const gone = () => {
    select(null);
    if (document.activeElement !== document.body && !detail.current?.contains(document.activeElement)) return;
    if (onGone) onGone();
    else list.current?.focus({ preventScroll: true });
  };
  useLayoutEffect(() => {
    if (selected && (!chosen || chosen.pendingRepoConfig)) gone();
  });
  return (
    <div ref={list} tabIndex={-1} className="decision-list" aria-label={t('review.waiting')} role="group">
      {!!panes.length && <div className="decision-layout" style={{ '--decision-rows': panes.length } as CSSProperties}>
        {panes.map((pane) => {
          const go = () => { close?.(); closeLoopDetail(); call('hideDashboard'); call('selectSession', { id: pane.id }); };
          const expanded = !pane.pendingRepoConfig && chosen?.id === pane.id;
          const key = rowKey(pane);
          const source = place(pane);
          const open = t('tooltip.dashboard.openPane', { title: pane.title });
          return (
            <div key={key} className="decision-row" data-pane-id={pane.id}>
              <button type="button" className="review-decision" onKeyDown={preventRepeat} aria-expanded={pane.pendingRepoConfig ? undefined : expanded}
                onClick={pane.pendingRepoConfig ? go : (event) => {
                  trigger.current = event.currentTarget;
                  select(expanded ? null : { id: pane.id, requestId: pane.pendingRequestId });
                }}>
                <Icon name={pane.pendingRepoConfig ? 'folder' : expanded ? 'chevron-down' : 'chevron-right'} size={14} />
                <span className="decision-source"><strong>{pane.title}</strong>
                  {source && <small>{source}</small>}
                  <Preview pane={pane} expanded={expanded} />
                  {held.includes(key) && <small className="decision-held">{t('review.held')}</small>}</span>
                <span className="decision-count">{pane.pendingRepoConfig ? t('repoConfig.title') : text.breakdown(decisionCounts(pane))}</span>
              </button>
              {expanded && chosen && (
                <div className="decision-detail" ref={detail} tabIndex={-1} role="group" aria-label={chosen.title}>
                  <Cards paneId={chosen.id} requestOnly={{
                    id: chosen.pendingRequestId, onGone: gone,
                    current: () => {
                      const live = selectedWaiting(desktopWork(store.getState().shell).waiting, selected);
                      return !!live && !live.pendingRepoConfig;
                    },
                    summary: (card, sending) => {
                      const info = details(card, t);
                      // Keep the original labelled field (including its code formatting) when it already names the target.
                      const targetInCard = card.kind === 'permission' && (card.headline === info.target ||
                        card.summary === info.target || card.fields.some((field) => field.value === info.target));
                      return <>
                        <div className="decision-heading" ref={revealDecision}>
                          <strong>{[chosen.title, source].filter(Boolean).join(' · ')}</strong>
                          <button type="button" className="work-link decision-hold" onKeyDown={preventRepeat} disabled={sending} title={t('review.held')} onClick={() => {
                            if (chosen.pendingRequestId && !held.includes(key)) setHeld([...held, key]);
                            select(null);
                            trigger.current?.focus();
                          }}>{t('review.hold')}</button>
                        </div>
                        {card.kind === 'permission' && info.reason && <div>{info.reason}</div>}
                        {card.kind !== 'antigravity' && <dl className="decision-facts">
                          {info.target && !targetInCard && <><dt>{t('review.target')}</dt><dd>{info.target}</dd></>}
                          {info.impact && <><dt>{t('review.impact')}</dt><dd>{info.impact}</dd></>}
                        </dl>}
                      </>;
                    },
                  }} />
                </div>
              )}
              <button type="button" className="icon-button decision-open" title={open} aria-label={open}
                onClick={go}>
                <Icon name="square-arrow-out-up-right" size={14} />
              </button>
            </div>
          );
        })}
      </div>}
    </div>
  );
}
