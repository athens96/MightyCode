// The same decisions in Work status and Review. Only the expanded pane fetches its current card.
import { useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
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

function Preview({ pane }: { pane: PaneInfo }) {
  const { t } = useServices();
  const card = useStoreSelector((state) => firstDecision(state.cards[pane.id]));
  // This row is keyed by request. The shell does not give a request creation time.
  const [seen] = useState(() => new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }));
  if (pane.pendingRepoConfig) return <small>{t('review.folder')}</small>;
  if (!pane.pendingRequestId) return pane.wait ? <small>{pane.wait}</small> : null;
  const info = card && decisionId(card) === pane.pendingRequestId ? details(card, t) : null;
  return <>
    {!info && pane.wait && <small>{pane.wait}</small>}
    {info?.target && <small title={info.target}>{info.target}</small>}
    {info?.impact && <small title={info.impact}>{info.impact}</small>}
    <small>{t('review.seen', { time: seen })}</small>
  </>;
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
    if (selected) detail.current?.focus();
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
              <button type="button" className="review-decision" aria-expanded={pane.pendingRepoConfig ? undefined : expanded}
                onClick={pane.pendingRepoConfig ? go : (event) => {
                  trigger.current = event.currentTarget;
                  select(expanded ? null : { id: pane.id, requestId: pane.pendingRequestId });
                }}>
                <Icon name={pane.pendingRepoConfig ? 'folder' : expanded ? 'chevron-down' : 'chevron-right'} size={14} />
                <span className="decision-source"><strong>{pane.title}</strong>
                  {source && <small>{source}</small>}
                  <Preview pane={pane} />
                  {held.includes(key) && <small className="decision-held">{t('review.held')}</small>}</span>
                <span className="decision-count">{pane.pendingRepoConfig ? t('repoConfig.title') : text.breakdown(decisionCounts(pane))}</span>
              </button>
              {expanded && chosen && (
                <div className="decision-detail" ref={detail} tabIndex={-1} role="group" aria-label={chosen.title}>
                  <strong>{[chosen.title, source].filter(Boolean).join(' · ')}</strong>
                  <Cards paneId={chosen.id} requestOnly={{
                    id: chosen.pendingRequestId, onGone: gone,
                    current: () => {
                      const live = selectedWaiting(desktopWork(store.getState().shell).waiting, selected);
                      return !!live && !live.pendingRepoConfig;
                    },
                    summary: (card, sending) => {
                      const info = details(card, t);
                      return <>
                        {info.reason && <div>{info.reason}</div>}
                        <dl className="decision-facts">
                          {info.target && <><dt>{t('review.target')}</dt><dd>{info.target}</dd></>}
                          {info.impact && <><dt>{t('review.impact')}</dt><dd>{info.impact}</dd></>}
                        </dl>
                        <button type="button" className="work-link decision-hold" disabled={sending} title={t('review.held')} onClick={() => {
                          if (chosen.pendingRequestId && !held.includes(key)) setHeld([...held, key]);
                          select(null);
                          trigger.current?.focus();
                        }}>{t('review.hold')}</button>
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
