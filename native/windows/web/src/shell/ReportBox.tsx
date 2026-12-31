// MC-90: the 알림 함 (once MC-73's report box): a panel at the window's right edge with two tabs. 일반 알림 holds a workspace's
// finished work (✅ done, ❌ failed: its pane, the request and a one-line summary, the host's notices.rs); 봇 알림 holds the bots'
// reports (MC-73: filtered by status and bot, by day, what needs the person and what failed first, a day's ✅ folded into one line,
// each with its items and links, cost and time, open the bot's pane, ask it more, run it again, 👍/👎; bot_report.rs). A card's
// 이동, or a double click on it, opens its pane and the pane's diagram on that run's request block. Opened from the status bar's bell
// (shell/Chrome.tsx), the 봇 tab's 리포트 and a bot row's menu (the 봇 알림 tab, that bot alone). MC-97: a third tab, 이벤트, lists the
// events that reached the automation layer and what each trigger listening to them did (eventRules.ts), with 시험 실행 per trigger.
// MC-99: above them, the trigger actions waiting for the person's approval (the event, the rule, what will run; 실행 / 건너뛰기),
// counted on the tab and the bell. MC-186: 👍/👎 take a one-line reason; above the bots' reports, the proposals made from them
// (lines for a bot's instructions, a SKILL.md) wait for 적용 / 버리기, with the static checks' findings and a warning when their
// source came from outside (bot_skills.rs).
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { useServices, useStoreSelector } from '../app/context';
import { useOffers } from '../app/offers';
import { VIRTUAL_LIST_THRESHOLD, useVirtualList } from '../conversation/virtualList';
import { safeExternalHttpUrl } from '../git/gitWorkbenchModel';
import { Markdown } from '../conversation/MarkdownView';
import { Icon } from '../icons/Icon';
import { choosePane } from './choosePane';
import { usePageOverlay } from './overlay';
import { BetaBadge } from './parts';
import {
  approvalsInOrder, eventDays, eventDots, eventTone, eventToneKeys, outcomeWords, replayable, shownFields, triggerRows, type Approval, type EventRecord,
} from './eventRules';
import {
  clockOf, filterReports, foldSameResults, groupByDay, isSameResults, lengthWords, noticeCounts, noticeDays, noticeMarks, openingTab, statusCounts, statusMarks,
  rerunChoice, type BotReport, type Notice, type NoticeFilter, type NoticeStatus, type NoticeTab, type ReportFilter, type ReportStatus,
  rerunConfirmArgs, type RerunPreview, type SameResults,
} from './reportRules';
import {
  blocked, findingKey, proposalTitleKey, proposalWhyKey, proposalsFor, reasonLine, reasonMax, type BotProposal,
} from './botSkillsRules';
import { SnapshotChangesBox } from './botSafetyParts';
import './reportBox.css';

/** The event that opens the box: its detail the tab and, for 봇 알림, a bot's handle to show alone. */
export const openReportBoxEvent = 'mighty:open-report-box';
interface OpenDetail { tab?: NoticeTab; handle?: string }
/** The 봇 알림 tab (a bot's own reports when `handle` is given). */
export function openReportBox(handle?: string) {
  window.dispatchEvent(new CustomEvent<OpenDetail>(openReportBoxEvent, { detail: { tab: 'bots', handle } }));
}
/** MC-577: the 이벤트 tab, where the approvals waiting are listed. */
export function openApprovals() {
  window.dispatchEvent(new CustomEvent<OpenDetail>(openReportBoxEvent, { detail: { tab: 'events' } }));
}
/** The bell: the tab with unread notices first. */
export function openNotices() {
  window.dispatchEvent(new CustomEvent<OpenDetail>(openReportBoxEvent, { detail: {} }));
}

const statusKeys: Record<ReportStatus, string> = {
  ok: 'bot.report.status.ok',
  report: 'bot.report.status.report',
  needs: 'bot.report.status.needs',
  failed: 'bot.report.status.failed',
};
const noticeKeys: Record<NoticeStatus, string> = { ok: 'notice.status.ok', failed: 'notice.status.failed' };
const filterOrder: ReportFilter[] = ['all', 'needs', 'failed', 'report', 'ok'];
const noticeFilterOrder: NoticeFilter[] = ['all', 'failed', 'ok'];

export interface ReportCardProps {
  report: BotReport;
  expanded: boolean;
  onToggle: () => void;
  onOpenPane: (focus: boolean) => void;
  onGo: () => void;
  onRerun: () => void;
  onThumb: (up: boolean) => void;
  onOpenUrl: (url: string) => void;
  /** MC-186: the one-line reason given with the thumb. */
  onReason?: (reason: string) => void;
  /** MC-179: revert the non-Git folder snapshot recorded for this run. */
  onRevert?: (snapshotId: string) => void;
  reverting?: boolean;
}

interface ReportDetail { body: string; files: string[]; steps: string[] }

function ReportReader({ report }: { report: BotReport }) {
  const { bridge, t } = useServices();
  const [detail, setDetail] = useState<ReportDetail | null>(null);
  const [note, setNote] = useState('');
  useEffect(() => {
    let active = true;
    void bridge.call<ReportDetail | null>('botReportDetail', { id: report.id })
      .then(value => { if (active) setDetail(value); }, () => { if (active) setNote(t('files.preview.failed')); });
    return () => { active = false; };
  }, [bridge, report.id, t]);
  async function fileAction(path: string, method: 'referenceOpen' | 'referenceReveal' | 'referencePreview') {
    setNote('');
    try {
      const value = await bridge.call<{ preview?: { text?: string } } | false | null>(method, { paneId: report.pane, path });
      if (method === 'referencePreview') {
        const text = value && value.preview?.text;
        if (!text) return setNote(t('bot.report.noText'));
        await navigator.clipboard.writeText(text);
        setNote(t('turnAudit.copied'));
      } else if (value === false) setNote(t('files.preview.failed'));
    } catch { setNote(t('files.preview.failed')); }
  }
  return <section className="report-reader" onDoubleClick={e => e.stopPropagation()}>
    {detail?.files.length ? <><b>{t('graph.resultFiles.rollUpTitle')}</b>
      {detail.files.map(path => <div className="report-actions" key={path}>
        <button type="button" className="link-button" onClick={() => void fileAction(path, 'referenceOpen')}>{path}</button>
        <button type="button" className="btn" onClick={() => void fileAction(path, 'referenceReveal')}>{t('menu.showInExplorer')}</button>
        <button type="button" className="btn" onClick={() => void fileAction(path, 'referencePreview')}>{t('bot.report.copy')}</button>
      </div>)}</> : null}
    {note && <p role="status">{note}</p>}
    {detail?.body && detail.body !== report.summary && <Markdown text={detail.body} paneId={report.pane ?? undefined} />}
    {detail?.steps.length ? <details><summary>{t('bot.report.process')}</summary>
      <ol>{detail.steps.map((step, i) => <li key={i}>{step}</li>)}</ol></details> : null}
  </section>;
}

export function ReportCard({ report: r, expanded, onToggle, onOpenPane, onGo, onRerun, onThumb, onOpenUrl, onReason, onRevert, reverting = false }: ReportCardProps) {
  const { t } = useServices();
  const offers = useOffers();
  const away = offers.off('selectSession', r.pane ?? undefined);
  const [asking, setAsking] = useState(false);
  const [reason, setReason] = useState(r.thumbReason ?? '');
  const thumb = (up: boolean) => {
    onThumb(up);
    // A new thumb asks for its reason (taking one back asks nothing).
    setAsking(r.thumb !== up && onReason !== undefined);
    setReason('');
  };
  return (
    <article className={'report-card status-' + r.status + (r.read ? '' : ' unread')} data-testid="report-card"
      title={r.pane && !away ? t('notice.goHelp') : undefined} onDoubleClick={r.pane && !away ? onGo : undefined}>
      <button type="button" className="report-card-head" aria-expanded={expanded} onClick={onToggle}>
        {!r.read && <span className="report-card-unread" title={t('bot.report.unread')} aria-label={t('bot.report.unread')} data-testid="report-card-unread" />}
        <b>@{r.handle}</b>
        <span className="report-card-job">{[r.job, clockOf(r.at)].filter(Boolean).join(' · ')}</span>
        <span className="spacer" />
        {r.repeat > 1 && <span className="report-repeat">{t('bot.report.repeat', { count: r.repeat })}</span>}
        <span className={'report-status status-' + r.status}>{statusMarks[r.status]} {t(statusKeys[r.status])}</span>
      </button>
      <p className="report-summary">{r.summary}</p>
      {expanded && r.pane && r.run && <ReportReader key={r.id} report={r} />}
      {r.items.length > 0 && (
        <ul className="report-items">
          {r.items.map((item, i) => (
            <li key={i}>
              {item.url ? <button type="button" className="link-button" title={item.url} onClick={() => onOpenUrl(item.url!)}>{item.text}</button> : item.text}
            </li>
          ))}
        </ul>
      )}
      {r.snapshot && (
        <SnapshotChangesBox
          snapshot={r.snapshot}
          busy={reverting}
          onRevert={onRevert}
          testIdPrefix="report-card-snapshot"
        />
      )}
      {expanded && (
        <div className="report-meta">
          {r.reason && <span>{t('bot.report.trigger', { reason: r.reason })}</span>}
          {typeof r.seconds === 'number' && <span>⏱ {lengthWords(r.seconds, (n) => t('bot.report.minutes', { n }), (n) => t('bot.report.seconds', { n }))}</span>}
          {typeof r.costUsd === 'number' && <span>💲{r.costUsd.toFixed(2)}</span>}
          {r.eventUrl && <button type="button" className="link-button" onClick={() => onOpenUrl(r.eventUrl!)}>{t('bot.report.event')}</button>}
        </div>
      )}
      <div className="report-actions">
        {r.pane && <button type="button" className="btn" disabled={away} data-testid="report-card-go" title={t('notice.goHelp')} onClick={onGo}>{t('notice.go')}</button>}
        {r.pane && <button type="button" className={'btn' + (r.status === 'needs' ? ' primary' : '')} disabled={away} onClick={() => onOpenPane(r.status === 'needs')}>{t(r.status === 'needs' ? 'bot.report.answer' : 'bot.report.open')}</button>}
        {r.pane && r.status !== 'needs' && <button type="button" className="btn" disabled={away} onClick={() => onOpenPane(true)}>{t('bot.report.followUp')}</button>}
        {r.record && <button type="button" className={'btn' + (r.status === 'failed' ? ' primary' : '')} onClick={onRerun}>{t('bot.report.rerun')}</button>}
        <span className="spacer" />
        {offers.has('botReportThumb') && <>
        <button type="button" className={'report-thumb' + (r.thumb === true ? ' on' : '')} aria-pressed={r.thumb === true} title={t('bot.report.useful')} onClick={() => thumb(true)}>👍</button>
        <button type="button" className={'report-thumb' + (r.thumb === false ? ' on' : '')} aria-pressed={r.thumb === false} title={t('bot.report.notUseful')} onClick={() => thumb(false)}>👎</button>
        </>}
      </div>
      {asking && onReason && typeof r.thumb === 'boolean' && (
        <form className="report-reason-form" data-testid="report-reason" onSubmit={(e) => { e.preventDefault(); onReason(reasonLine(reason)); setAsking(false); }}>
          <input className="dialog-field report-reason-input" value={reason} maxLength={reasonMax} autoFocus aria-label={t('bot.report.reason')}
            placeholder={t(r.thumb ? 'bot.report.reasonUp' : 'bot.report.reasonDown')} onChange={(e) => setReason(e.target.value)} />
          <button type="submit" className="btn" disabled={reasonLine(reason) === ''}>{t('bot.report.reasonSave')}</button>
          <button type="button" className="icon-button" title={t('bot.dialog.cancel')} aria-label={t('bot.dialog.cancel')} onClick={() => setAsking(false)}><Icon name="x" size={12} /></button>
        </form>
      )}
      {!asking && r.thumbReason && typeof r.thumb === 'boolean' && (
        <p className="report-reason" data-testid="report-reason-saved">{r.thumb ? '👍' : '👎'} {r.thumbReason}</p>
      )}
    </article>
  );
}

/** MC-439: the line a day's same results fold under: the bot, its job, how many and the words they said. It runs nothing; unfolded,
 *  each run below it is its own card with its own result, rating and 다시 실행. */
export function SameResultsLine({ group, open, onToggle }: { group: SameResults; open: boolean; onToggle: () => void }) {
  const { t } = useServices();
  const newest = group.first;
  const unread = group.reports.some((r) => !r.read);
  return (
    <article className="report-card same-results" data-testid="report-same-results">
      <button type="button" className="report-card-head" aria-expanded={open} onClick={onToggle}>
        {unread && <span className="report-card-unread" title={t('bot.report.unread')} aria-label={t('bot.report.unread')} />}
        <b>@{newest.handle}</b>
        <span className="report-card-job">{t('bot.report.sameGroup', { count: group.reports.length, job: group.job || clockOf(newest.at) })}</span>
        <span className="spacer" />
        <span className={'report-status status-' + newest.status}>{statusMarks[newest.status]} {t(statusKeys[newest.status])}</span>
      </button>
      <p className="report-summary">{newest.summary}</p>
      {open && <p className="bot-wizard-muted">{t('bot.report.sameGroupHint')}</p>}
    </article>
  );
}

/** MC-441: before 다시 실행: the job, where it works, what it does, what changed since that run and what blocks it now; it runs only on
 *  the person's yes, the same conditions or the job as it is now, and never while something blocks it. */
export function RerunConfirm({ report, preview, busy, onRun, onCancel }: {
  report: Pick<BotReport, 'handle'>; preview: RerunPreview; busy: boolean; onRun: () => void; onCancel: () => void;
}) {
  const { t } = useServices();
  const choice = rerunChoice(preview);
  return (
    <article className="report-card rerun-confirm" data-testid="rerun-confirm" role="group" aria-label={t('bot.report.rerunCheck')}>
      <div className="report-card-head">
        <span className={'tone-dot ' + (choice ? 'dot-wait' : 'dot-err')} aria-hidden="true" />
        <b>{t('bot.report.rerunCheck')}</b>
        <span className="report-card-job">@{report.handle}</span>
      </div>
      <dl className="approval-lines">
        <div><dt>{t('bot.report.rerunJob')}</dt><dd>{[preview.name, preview.workspace].filter(Boolean).join(' · ')}</dd></div>
        {preview.subject && <div><dt>{t('bot.report.rerunSubject')}</dt><dd>{preview.subject}</dd></div>}
        <div><dt>{t('automation.approvals.what')}</dt><dd className="approval-what">{preview.what}</dd></div>
        {preview.folder && <div><dt>{t('bot.report.rerunFolder')}</dt><dd>{preview.folder}</dd></div>}
      </dl>
      {preview.same && preview.blocked.length === 0 && <p className="bot-wizard-muted" data-testid="rerun-same">{t('bot.report.rerunUnchanged')}</p>}
      {preview.changes.length > 0 && (
        <ul className="proposal-findings" data-testid="rerun-changes">
          {preview.changes.map((c) => <li key={c}><span className="tone-dot dot-wait" aria-hidden="true" /> {t('bot.report.rerunChanged')}: {c}</li>)}
        </ul>
      )}
      {preview.blocked.length > 0 && (
        <ul className="proposal-findings" data-testid="rerun-blocked" role="alert">
          {preview.blocked.map((b) => <li key={b}><span className="tone-dot dot-err" aria-hidden="true" /> {t('bot.report.rerunBlocked')}: {b}</li>)}
        </ul>
      )}
      <div className="report-actions">
        {choice && <button type="button" className="btn primary" disabled={busy} data-testid="rerun-confirm-run" onClick={onRun}>{t(choice)}</button>}
        <button type="button" className="btn" data-testid="rerun-confirm-cancel" onClick={onCancel}>{t('bot.dialog.cancel')}</button>
      </div>
    </article>
  );
}

/** MC-90: a general notice: where it ran, when, how it ended, what it was asked and what it said; 이동 (or a double click) opens it. */
export function NoticeCard({ notice: n, onRead, onGo, onClear }: { notice: Notice; onRead: () => void; onGo: () => void; onClear: () => void }) {
  const { t } = useServices();
  return (
    <article className={'report-card notice-card status-' + n.status + (n.read ? '' : ' unread')} data-testid="notice-card"
      title={n.pane ? t('notice.goHelp') : undefined} onDoubleClick={n.pane ? onGo : undefined}>
      <button type="button" className="report-card-head" onClick={onRead}>
        {!n.read && <span className="report-card-unread" title={t('bot.report.unread')} aria-label={t('bot.report.unread')} />}
        <b>{n.title}</b>
        <span className="report-card-job">
          {[n.workspace, clockOf(n.at), typeof n.seconds === 'number' ? '⏱ ' + lengthWords(n.seconds, (m) => t('bot.report.minutes', { n: m }), (s) => t('bot.report.seconds', { n: s })) : '']
            .filter(Boolean).join(' · ')}
        </span>
        <span className="spacer" />
        <span className={'report-status status-' + n.status}>{noticeMarks[n.status]} {t(noticeKeys[n.status])}</span>
      </button>
      <p className="report-summary">{n.summary}</p>
      {n.request && <p className="notice-request"><span>{t('notice.request')}</span>{n.request}</p>}
      <div className="report-actions">
        {n.pane && <button type="button" className={'btn' + (n.status === 'failed' ? ' primary' : '')} data-testid="notice-card-go" onClick={onGo}>{t('notice.go')}</button>}
        <span className="spacer" />
        <button type="button" className="icon-button" title={t('notice.clear')} aria-label={t('notice.clear')} onClick={onClear}><Icon name="x" size={12} /></button>
      </div>
    </article>
  );
}

/** MC-97: one event of the 이벤트 tab: its type and subject, where it came from and when, its title; unfolded, each trigger it reached
 *  with ✓ fired or ✗ why, 시험 실행 for each, and the fields a `where` condition may read. */
export function EventCard({ record: r, expanded, onToggle, onReplay, onOpenUrl }: {
  record: EventRecord; expanded: boolean; onToggle: () => void; onReplay: (trigger: string) => void; onOpenUrl: (url: string) => void;
}) {
  const { t } = useServices();
  const e = r.event;
  const tone = eventTone(r);
  const rows = triggerRows(r);
  const fields = shownFields(e);
  return (
    <article className="report-card event-card" data-testid="event-card">
      <button type="button" className="report-card-head" aria-expanded={expanded} onClick={onToggle}>
        <span className={'tone-dot ' + eventDots[tone]} aria-hidden="true" />
        <b className="event-type">{e.type || '—'}</b>
        <span className="report-card-job">{e.subject}</span>
        <span className="spacer" />
        <span className={'report-status event-status tone-' + tone}>{t(eventToneKeys[tone])}</span>
      </button>
      <div className="event-meta">{[e.source, clockOf(e.time), e.actor ?? ''].filter(Boolean).join(' · ')}</div>
      {e.title && <p className="report-summary">{e.title}</p>}
      {expanded && (
        <div className="event-detail">
          {rows.length === 0 && <p className="bot-wizard-muted">{t('automation.events.noTrigger')}</p>}
          {rows.map((row) => (
            <div key={row.key} className="event-trigger" data-testid="event-trigger">
              <div className="event-trigger-head">
                <b>{row.name}</b>
                {row.workspace && <span className="report-card-job">{row.workspace}</span>}
                <span className="spacer" />
                {replayable(row) && (
                  <button type="button" className="btn" data-testid="event-replay" title={t('automation.events.replayHelp')} onClick={() => onReplay(row.key)}>
                    {t('automation.events.replay')}
                  </button>
                )}
              </div>
              <ul className="event-outcomes">
                {row.outcomes.map((o, i) => (
                  <li key={i} className={'outcome-' + o.outcome}>
                    {outcomeWords(o, t)}{o.replay ? ` · ${t('automation.events.replay')}` : ''}
                  </li>
                ))}
              </ul>
            </div>
          ))}
          {e.url && <button type="button" className="link-button" onClick={() => onOpenUrl(e.url!)}>{t('bot.report.event')}</button>}
          {fields.length > 0 && (
            <details className="event-fields">
              <summary>{t('automation.events.fields')}</summary>
              <dl>{fields.map(([key, value]) => <div key={key}><dt>{key}</dt><dd>{value}</dd></div>)}</dl>
            </details>
          )}
        </div>
      )}
    </article>
  );
}

/** MC-186: a proposal made from a bot's feedback or a run that went well: what it adds (lines for the instructions, a SKILL.md), why,
 *  the draft as it will be written, what the static checks found, a warning when its source came from outside, and 적용 / 버리기.
 *  Waiting shows as the header's dot and words, never a colored edge. */
export function ProposalCard({ proposal: p, busy, onDecide }: { proposal: BotProposal; busy: boolean; onDecide: (apply: boolean) => void }) {
  const { t } = useServices();
  const stop = blocked(p.findings);
  return (
    <article className="report-card proposal-card" data-testid="proposal-card">
      <div className="report-card-head">
        <span className={'tone-dot ' + (stop ? 'dot-err' : 'dot-wait')} aria-hidden="true" />
        <b>@{p.handle}</b>
        <span className="report-card-job">{t(proposalTitleKey(p))}{p.slug ? ` · ${p.slug}` : ''}</span>
        <span className="spacer" />
        <span className="report-status event-status tone-awaiting">{t('bot.proposal.waiting')}</span>
      </div>
      <p className="report-summary">{t(proposalWhyKey(p), { summary: p.summary })}</p>
      {p.external && <p className="proposal-warn" role="alert" data-testid="proposal-external"><span className="tone-dot dot-wait" aria-hidden="true" /> {t('bot.proposal.external')}</p>}
      {p.findings.length > 0 && (
        <ul className="proposal-findings" data-testid="proposal-findings">
          {p.findings.map((f, i) => (
            <li key={i} className={'finding-' + f.severity}><span className={'tone-dot ' + (f.severity === 'block' ? 'dot-err' : 'dot-wait')} aria-hidden="true" /> {t(findingKey(f.kind))}: <code>{f.detail}</code></li>
          ))}
        </ul>
      )}
      <pre className="proposal-draft" aria-label={t(proposalTitleKey(p))}>{p.draft}</pre>
      <p className="bot-wizard-muted proposal-hint">{t(p.kind === 'skill' ? 'bot.proposal.hint.skill' : 'bot.proposal.hint.rules')}</p>
      <div className="report-actions">
        <button type="button" className="btn primary" disabled={busy || stop} data-testid="proposal-apply" title={stop ? t('bot.skills.blocked') : undefined} onClick={() => onDecide(true)}>{t('bot.proposal.apply')}</button>
        <button type="button" className="btn" disabled={busy} data-testid="proposal-discard" onClick={() => onDecide(false)}>{t('bot.proposal.discard')}</button>
      </div>
    </article>
  );
}

/** MC-99: an action waiting for the person: the event (type and subject, its title), the rule and where, what will run, and
 *  실행 / 건너뛰기. Waiting shows as the header's dot and words, never a colored edge. */
export function ApprovalCard({ approval: a, busy, paused = false, onDecide }: { approval: Approval; busy: boolean; paused?: boolean; onDecide: (run: boolean) => void }) {
  const { t } = useServices();
  return (
    <article className="report-card approval-card" data-testid="approval-card">
      <div className="report-card-head approval-head">
        <span className="tone-dot dot-wait" aria-hidden="true" />
        <b className="event-type">{a.event.type || '—'}</b>
        <span className="report-card-job">{a.event.subject}</span>
        <span className="spacer" />
        <span className="report-status event-status tone-awaiting">{t('automation.events.tone.awaiting')}</span>
      </div>
      {a.event.title && <p className="report-summary">{a.event.title}</p>}
      <dl className="approval-lines">
        <div><dt>{t('automation.approvals.rule')}</dt><dd>{[a.name, a.workspace].filter(Boolean).join(' · ')}</dd></div>
        <div><dt>{t('automation.approvals.what')}</dt><dd className="approval-what">{a.what}</dd></div>
        {a.preview && <div><dt>{t('automation.preview.title')}</dt><dd>{a.preview}</dd></div>}
        <div><dt>{t('automation.approvals.when')}</dt><dd>{clockOf(a.at)}</dd></div>
      </dl>
      <div className="report-actions">
        <button type="button" className="btn primary" disabled={busy || paused} data-testid="approval-run" onClick={() => onDecide(true)}>{t('automation.approvals.run')}</button>
        <button type="button" className="btn" disabled={busy} data-testid="approval-skip" onClick={() => onDecide(false)}>{t('automation.approvals.skip')}</button>
      </div>
    </article>
  );
}

/** One flattened row in the report/notice box body so long day-grouped feeds can be windowed past 50 items (MC-303). */
export type ReportFeedItem =
  | { kind: 'day'; key: string; title: string }
  | { kind: 'notice'; key: string; notice: Notice }
  | { kind: 'report'; key: string; report: BotReport }
  | { kind: 'fold'; key: string; dayKey: string; count: number; bots: string }
  | { kind: 'same'; key: string; group: SameResults }
  | { kind: 'event'; key: string; record: EventRecord };

function estimateFeedItemHeight(item: ReportFeedItem): number {
  switch (item.kind) {
    case 'day': return 34;
    case 'fold': return 38;
    case 'same': return 84;
    case 'event': return 92;
    case 'notice': return item.notice.request ? 124 : 102;
    case 'report': return 126 + Math.min(6, item.report.items.length) * 20;
  }
}

/** Windowed feed list inside `.report-box-body` (or standalone in tests/benchmarks). */
export function ReportFeedList({
  items,
  scrollRef,
  renderItem,
  virtualize = true,
}: {
  items: readonly ReportFeedItem[];
  scrollRef?: RefObject<HTMLElement | null>;
  renderItem: (item: ReportFeedItem) => ReactNode;
  virtualize?: boolean;
}) {
  const rootRef = useRef<HTMLDivElement>(null);
  const getKey = useCallback((item: ReportFeedItem) => item.key, []);
  const list = useVirtualList({
    items,
    getKey,
    estimateHeight: estimateFeedItemHeight,
    scrollRef,
    rootRef,
    enabled: virtualize,
  });

  if (!list.windowed) {
    return (
      <div ref={rootRef}>
        {items.map((item) => (
          <div key={item.key} style={{ display: 'flow-root' }}>
            {renderItem(item)}
          </div>
        ))}
      </div>
    );
  }

  return (
    <div
      ref={rootRef}
      data-windowed="1"
      data-total-count={items.length}
      style={{ paddingTop: list.topPad, paddingBottom: list.bottomPad }}
    >
      {list.visibleItems.map(({ item, key }) => (
        // `display: flow-root` contains the card's 8px bottom margin inside the observed border box so row offsets never drift.
        <div key={key} data-vkey={key} ref={list.observeRow} style={{ display: 'flow-root' }}>
          {renderItem(item)}
        </div>
      ))}
    </div>
  );
}

/** Mounted once in the shell: shows the box while it is open. */
export function ReportBoxHost() {
  const [open, setOpen] = useState<OpenDetail | null>(null);
  useEffect(() => {
    const show = (event: Event) => setOpen((event as CustomEvent<OpenDetail | undefined>).detail ?? {});
    window.addEventListener(openReportBoxEvent, show);
    return () => window.removeEventListener(openReportBoxEvent, show);
  }, []);
  return open ? <ReportBox key={(open.tab ?? '') + (open.handle ?? '')} tab={open.tab} handle={open.handle ?? null} onClose={() => setOpen(null)} /> : null;
}

function ReportBox({ tab: asked, handle: initial, onClose }: { tab?: NoticeTab; handle: string | null; onClose: () => void }) {
  const { t, bridge, store } = useServices();
  usePageOverlay(true);
  const reportsUnread = useStoreSelector((state) => state.shell?.botReportsUnread ?? 0);
  const noticesUnread = useStoreSelector((state) => state.shell?.noticesUnread ?? 0);
  const eventsVersion = useStoreSelector((state) => state.shell?.eventInboxVersion ?? 0);
  const automationPaused = useStoreSelector((state) => state.shell?.automationPaused ?? false);
  const approvalsWaiting = useStoreSelector((state) => state.shell?.automationApprovals ?? 0);
  const [tab, setTab] = useState<NoticeTab>(() => asked ?? (approvalsWaiting > 0 ? 'events' : openingTab(noticesUnread, reportsUnread)));
  const [approvals, setApprovals] = useState<Approval[]>([]);
  const [deciding, setDeciding] = useState<string | null>(null);
  type Briefing = { at: number; rows: Pick<BotReport, 'id' | 'handle' | 'summary'>[] };
  const [briefing, setBriefing] = useState<Briefing | null>(null);
  const [digestTime, setDigestTime] = useState('');
  const [reports, setReports] = useState<BotReport[] | null>(null);
  const [proposals, setProposals] = useState<BotProposal[]>([]);
  const [notices, setNotices] = useState<Notice[] | null>(null);
  const [events, setEvents] = useState<EventRecord[] | null>(null);
  const [filter, setFilter] = useState<ReportFilter>('all');
  const [noticeFilter, setNoticeFilter] = useState<NoticeFilter>('all');
  const [handle, setHandle] = useState<string | null>(initial);
  const [unfolded, setUnfolded] = useState<string[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  // Read again whenever the host's unread counts move (a new one came, one was read).
  const loadReports = useCallback(() => {
    void bridge.call<{ reports: BotReport[]; digestTime?: string; briefing?: Briefing }>('botReports').then((value) => {
      setReports(value.reports);
      setDigestTime(value.digestTime ?? '');
      setBriefing(value.briefing ?? null);
    // MC-601: read every minute: one that failed leaves the reports listed.
    }, () => setReports((list) => list ?? []));
  }, [bridge]);
  const loadNotices = useCallback(() => {
    void bridge.call<{ notices: Notice[] }>('notices').then((value) => setNotices(value.notices), () => setNotices([]));
  }, [bridge]);
  useEffect(loadReports, [loadReports, reportsUnread]);
  useEffect(() => {
    if (tab !== 'bots' || !digestTime) return;
    const timer = window.setInterval(loadReports, 60_000);
    return () => window.clearInterval(timer);
  }, [digestTime, tab, loadReports]);
  // MC-186: the proposals, read with the reports (they are counted with them).
  const loadProposals = useCallback(() => {
    void bridge.call<{ proposals: BotProposal[] }>('botProposals').then((value) => setProposals(value.proposals ?? []), () => setProposals([]));
  }, [bridge]);
  useEffect(loadProposals, [loadProposals, reportsUnread]);
  useEffect(loadNotices, [loadNotices, noticesUnread]);
  // MC-97: the event inbox, read while its tab shows and again whenever it changes.
  const loadEvents = useCallback(() => {
    if (tab !== 'events') return;
    void bridge.call<{ events: EventRecord[] }>('automationEvents').then((value) => setEvents(value.events), () => setEvents([]));
  }, [bridge, tab]);
  useEffect(loadEvents, [loadEvents, eventsVersion]);
  // MC-99: the approvals waiting, read with the events.
  const loadApprovals = useCallback(() => {
    if (tab !== 'events') return;
    void bridge.call<{ approvals: Approval[] }>('automationApprovals').then((value) => setApprovals(approvalsInOrder(value.approvals ?? [])), () => setApprovals([]));
  }, [bridge, tab]);
  useEffect(loadApprovals, [loadApprovals, eventsVersion, approvalsWaiting]);
  useEffect(() => {
    const key = (event: KeyboardEvent) => { if (event.key === 'Escape') onClose(); };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [onClose]);

  const handles = useMemo(() => [...new Set((reports ?? []).map((r) => r.handle))].sort(), [reports]);
  const counts = useMemo(() => statusCounts(filterReports(reports ?? [], 'all', handle)), [reports, handle]);
  const days = useMemo(() => groupByDay(filterReports(reports ?? [], filter, handle), new Date(), filter === 'ok'), [reports, filter, handle]);
  const noticeCount = useMemo(() => noticeCounts(notices ?? []), [notices]);
  const noticeByDay = useMemo(() => noticeDays(notices ?? [], noticeFilter, new Date()), [notices, noticeFilter]);
  const eventsByDay = useMemo(() => eventDays(events ?? [], new Date()), [events]);

  // MC-91: what the open tab lists is read as soon as it shows (on opening, on a tab switch, and what comes in while it is open);
  // the ones new to this visit keep their dot until the box closes, so what is new still shows.
  const [seenNew, setSeenNew] = useState<ReadonlySet<string>>(() => new Set());
  useEffect(() => {
    if (tab !== 'general' || !notices) return;
    const fresh = notices.filter((n) => !n.read).map((n) => n.id);
    if (fresh.length === 0) return;
    setSeenNew((seen) => new Set([...seen, ...fresh]));
    setNotices((list) => list?.map((n) => (n.read ? n : { ...n, read: true })) ?? null);
    void bridge.call('noticeRead', {}).catch(() => {});
  }, [tab, notices, bridge]);
  useEffect(() => {
    if (tab !== 'bots' || !reports) return;
    const fresh = filterReports(reports, 'all', handle).filter((r) => !r.read).map((r) => r.id);
    if (fresh.length === 0) return;
    setSeenNew((seen) => new Set([...seen, ...fresh]));
    setReports((list) => list?.map((r) => (fresh.includes(r.id) ? { ...r, read: true } : r)) ?? null);
    for (const id of fresh) void bridge.call('botReportRead', { id }).catch(() => {});
  }, [tab, reports, handle, bridge]);
  const shownRead = <T extends { id: string; read: boolean }>(item: T): T => (seenNew.has(item.id) ? { ...item, read: false } : item);

  const read = (id?: string) => {
    setReports((list) => list?.map((r) => (id === undefined || r.id === id ? { ...r, read: true } : r)) ?? null);
    void bridge.call('botReportRead', id ? { id } : {}).catch(() => {});
  };
  const readNotice = (id?: string) => {
    setNotices((list) => list?.map((n) => (id === undefined || n.id === id ? { ...n, read: true } : n)) ?? null);
    void bridge.call('noticeRead', id ? { id } : {}).catch(() => {});
  };
  const clearNotice = (id?: string) => {
    setNotices((list) => list?.filter((n) => (id === undefined ? !n.read : n.id !== id)) ?? null);
    void bridge.call('noticeClear', id ? { id } : {}).catch(() => {});
  };
  const select = (pane: string) => choosePane({ bridge, store }, pane);
  // 이동: the pane chosen (its workspace with it) and its diagram opened on the run's request block; the box makes way.
  const go = (pane: string | null | undefined, run: string | null | undefined) => {
    if (!pane) return;
    if (!store.getState().snapshot?.sessions.some((s) => s.id === pane)) {
      setNote(t('notice.paneGone'));
      return;
    }
    select(pane);
    store.dispatch({ kind: 'aim', paneId: pane, ...(run ? { runId: run } : {}) });
    onClose();
  };
  const openPane = (report: BotReport, focus: boolean) => {
    read(report.id);
    if (!report.pane) return;
    select(report.pane);
    if (focus) window.setTimeout(() => (document.querySelector('[data-testid="composer-input"]') as HTMLTextAreaElement | null)?.focus(), 150);
  };
  // MC-441: 다시 실행 asks first: what it starts and what changed; nothing runs until the person says yes.
  const [rerunAsk, setRerunAsk] = useState<{ report: BotReport; preview: RerunPreview } | null>(null);
  const [rerunning, setRerunning] = useState(false);
  const rerun = (report: BotReport) => {
    read(report.id);
    setNote(null);
    void bridge.call<RerunPreview>('botReportRerunPreview', { id: report.id }).then(
      (preview) => {
        if (!preview || preview.error) setNote(preview?.error ?? t('automation.retry.gone'));
        else setRerunAsk({ report, preview: { ...preview, changes: preview.changes ?? [], blocked: preview.blocked ?? [] } });
      },
      () => setNote(t('automation.retry.gone')),
    );
  };
  const rerunConfirmed = (report: BotReport, preview: RerunPreview) => {
    setRerunning(true);
    void bridge.call<{ ok?: boolean; error?: string }>('botReportRerun', rerunConfirmArgs({ id: report.id }, preview)).then(
      (answer) => setNote(answer.error ?? t('bot.report.rerunStarted', { handle: report.handle })),
      () => setNote(t('automation.retry.gone')),
    ).finally(() => { setRerunning(false); setRerunAsk(null); });
  };
  const thumb = (report: BotReport, up: boolean) => {
    const next = report.thumb === up ? null : up;
    setReports((list) => list?.map((r) => (r.id === report.id ? { ...r, thumb: next, thumbReason: null } : r)) ?? null);
    void bridge.call('botReportThumb', { id: report.id, up: next }).then(loadProposals, () => {});
  };
  // MC-186: the reason given with the thumb; a third 👎 with one may bring a proposal.
  const reasonFor = (report: BotReport, reason: string) => {
    const current = reports?.find((r) => r.id === report.id)?.thumb ?? report.thumb;
    if (typeof current !== 'boolean') return;
    setReports((list) => list?.map((r) => (r.id === report.id ? { ...r, thumbReason: reason || null } : r)) ?? null);
    void bridge.call('botReportThumb', { id: report.id, up: current, reason }).then(loadProposals, () => {});
  };
  const [decidingProposal, setDecidingProposal] = useState<string | null>(null);
  const [revertingSnapshot, setRevertingSnapshot] = useState<string | null>(null);
  const revertSnapshot = (snapshotId: string) => {
    setRevertingSnapshot(snapshotId);
    void bridge.call<{ ok?: boolean; note?: string; error?: string }>('botSnapshotRevert', { snapshotId }).then(
      (answer) => {
        setNote(answer.error ?? answer.note ?? null);
        if (answer.ok === true) loadReports();
      },
      () => setNote(t('automation.retry.gone')),
    ).finally(() => setRevertingSnapshot(null));
  };
  const decideProposal = (proposal: BotProposal, apply: boolean) => {
    setDecidingProposal(proposal.id);
    void bridge.call<{ ok?: boolean; note?: string; error?: string }>('botProposalDecide', { id: proposal.id, apply }).then(
      (answer) => {
        setNote(answer.error ?? answer.note ?? null);
        if (answer.ok === true) setProposals((list) => list.filter((p) => p.id !== proposal.id));
      },
      () => setNote(t('bot.proposal.gone')),
    ).finally(() => setDecidingProposal(null));
  };
  const shownProposals = useMemo(() => proposalsFor(proposals, handle), [proposals, handle]);
  // MC-97: 시험 실행: the event run again against one trigger; the host says what came of it.
  const replay = (record: EventRecord, trigger: string) => {
    void bridge.call<{ ok?: boolean; note?: string; error?: string }>('automationEventReplay', { id: record.id, trigger }).then(
      (answer) => setNote(answer.error ?? answer.note ?? null),
      () => setNote(t('automation.events.gone')),
    );
  };
  // MC-99: 실행 or 건너뛰기; the host says what came of it.
  const decide = (approval: Approval, run: boolean) => {
    setDeciding(approval.id);
    void bridge.call<{ ok?: boolean; note?: string; error?: string }>('automationApprovalDecide', { id: approval.id, run }).then(
      (answer) => {
        setNote(answer.error ?? answer.note ?? null);
        if (answer.ok === true) setApprovals((list) => list.filter((a) => a.id !== approval.id));
      },
      () => setNote(t('automation.policy.approvalGone')),
    ).finally(() => setDeciding(null));
  };
  const clearEvents = () => {
    setEvents([]);
    void bridge.call('automationEventsClear', {}).catch(() => {});
  };
  const dayTitle = (key: string) => (key === 'today' ? t('bot.report.today') : key === 'yesterday' ? t('bot.report.yesterday') : key);

  const bodyRef = useRef<HTMLDivElement>(null);
  const openUrl = (url: string) => {
    const safe = safeExternalHttpUrl(url);
    if (safe) void bridge.call('openUrl', { url: safe }).catch(() => {});
  };
  const card = (r: BotReport) => {
    const expanded = open === r.id;
    return (
      <ReportCard
        key={r.id}
        report={shownRead(r)}
        expanded={expanded}
        onToggle={() => { setOpen(expanded ? null : r.id); if (!r.read) read(r.id); }}
        onOpenPane={(focus) => openPane(r, focus)}
        onGo={() => { read(r.id); go(r.pane, r.run); }}
        onRerun={() => rerun(r)}
        onThumb={(up) => thumb(r, up)}
        onOpenUrl={openUrl}
        onReason={(reason) => reasonFor(r, reason)}
        onRevert={revertSnapshot}
        reverting={r.snapshot?.id != null && revertingSnapshot === r.snapshot.id}
      />
    );
  };
  const sameLine = (group: SameResults) => {
    const shown = unfolded.includes(group.key);
    return <SameResultsLine key={group.key} group={group} open={shown}
      onToggle={() => setUnfolded((prev) => (shown ? prev.filter((k) => k !== group.key) : [...prev, group.key]))} />;
  };
  const dayCards = (list: readonly BotReport[]) => foldSameResults(list).map((entry) => (!isSameResults(entry) ? card(entry) : (
    <section key={entry.key} className="report-same-group">
      {sameLine(entry)}
      {unfolded.includes(entry.key) && entry.reports.map(card)}
    </section>
  )));
  const noticeCard = (n: Notice) => (
    <NoticeCard key={n.id} notice={shownRead(n)} onRead={() => { if (!n.read) readNotice(n.id); }} onGo={() => { readNotice(n.id); go(n.pane, n.run); }} onClear={() => clearNotice(n.id)} />
  );
  const feedItems = useMemo<ReportFeedItem[]>(() => {
    const out: ReportFeedItem[] = [];
    if (tab === 'events') {
      for (const day of eventsByDay) {
        out.push({ kind: 'day', key: 'day:events:' + day.key, title: dayTitle(day.key) });
        for (const record of day.events) out.push({ kind: 'event', key: 'event:' + record.id, record });
      }
      return out;
    }
    if (tab === 'general') {
      for (const day of noticeByDay) {
        out.push({ kind: 'day', key: 'day:general:' + day.key, title: dayTitle(day.key) });
        for (const notice of day.notices) out.push({ kind: 'notice', key: 'notice:' + notice.id, notice });
      }
      return out;
    }
    for (const day of days) {
      out.push({ kind: 'day', key: 'day:bots:' + day.key, title: dayTitle(day.key) });
      for (const entry of foldSameResults(day.shown)) {
        if (!isSameResults(entry)) {
          out.push({ kind: 'report', key: 'report:' + entry.id, report: entry });
          continue;
        }
        out.push({ kind: 'same', key: entry.key, group: entry });
        if (unfolded.includes(entry.key)) for (const report of entry.reports) out.push({ kind: 'report', key: 'report:' + report.id, report });
      }
      if (day.quiet.length > 0) {
        if (unfolded.includes(day.key)) {
          for (const report of day.quiet) out.push({ kind: 'report', key: 'report:' + report.id, report });
        } else {
          out.push({
            kind: 'fold',
            key: 'fold:' + day.key,
            dayKey: day.key,
            count: day.quiet.length,
            bots: [...new Set(day.quiet.map((r) => '@' + r.handle))].join(' '),
          });
        }
      }
    }
    return out;
  }, [tab, eventsByDay, noticeByDay, days, unfolded, t]);
  const renderFeedItem = (item: ReportFeedItem) => {
    switch (item.kind) {
      case 'day':
        return <h4 className="report-day">{item.title}</h4>;
      case 'notice':
        return noticeCard(item.notice);
      case 'report':
        return card(item.report);
      case 'fold':
        return (
          <button type="button" className="report-fold" onClick={() => setUnfolded((prev) => [...prev, item.dayKey])}>
            ✅ {t('bot.report.quiet', { count: item.count, bots: item.bots })}
          </button>
        );
      case 'same':
        return sameLine(item.group);
      case 'event':
        return (
          <EventCard
            record={item.record}
            expanded={open === item.record.id}
            onToggle={() => setOpen(open === item.record.id ? null : item.record.id)}
            onReplay={(trigger) => replay(item.record, trigger)}
            onOpenUrl={openUrl}
          />
        );
    }
  };

  return createPortal(
    <aside className="report-box" data-page-overlay="" data-testid="report-box" role="dialog" aria-label={t('notice.title')}>
      <header className="report-box-head">
        <Icon name="bell" size={15} />
        <b>{t('notice.title')}</b>
        <span className="spacer" />
        {tab === 'general' && <button type="button" className="btn text" disabled={!(notices ?? []).some((n) => n.read)} onClick={() => clearNotice()}>{t('notice.clearRead')}</button>}
        {tab === 'events' && <button type="button" className="btn text" disabled={(events ?? []).length === 0} onClick={clearEvents}>{t('automation.events.clear')}</button>}
        <button type="button" className="icon-button" title={t('bot.dialog.cancel')} aria-label={t('bot.dialog.cancel')} onClick={onClose}><Icon name="x" size={14} /></button>
      </header>
      <div className="report-box-tabs" role="tablist" aria-label={t('notice.title')}>
        <button type="button" role="tab" aria-selected={tab === 'general'} className={tab === 'general' ? 'on' : ''} data-testid="notice-tab-general" onClick={() => setTab('general')}>
          {t('notice.tab.general')}{noticesUnread > 0 && <span className="report-box-count">{noticesUnread}</span>}
        </button>
        <button type="button" role="tab" aria-selected={tab === 'bots'} className={tab === 'bots' ? 'on' : ''} data-testid="notice-tab-bots" onClick={() => setTab('bots')}>
          {t('notice.tab.bots')}<BetaBadge />{reportsUnread > 0 && <span className="report-box-count">{reportsUnread}</span>}
        </button>
        <button type="button" role="tab" aria-selected={tab === 'events'} className={tab === 'events' ? 'on' : ''} data-testid="notice-tab-events" onClick={() => setTab('events')}>
          {t('notice.tab.events')}{approvalsWaiting > 0 && <span className="report-box-count" title={t('automation.approvals.title')}>{approvalsWaiting}</span>}
        </button>
      </div>
      {tab === 'events' ? null : tab === 'general' ? (
        <div className="report-box-filters">
          {noticeFilterOrder.map((f) => (
            <button key={f} type="button" className={'bot-wizard-chip' + (noticeFilter === f ? ' on' : '')} aria-pressed={noticeFilter === f} onClick={() => setNoticeFilter(f)}>
              {f === 'all' ? t('bot.report.all') : `${noticeMarks[f]} ${t(noticeKeys[f])} ${noticeCount[f]}`}
            </button>
          ))}
        </div>
      ) : (
        <div className="report-box-filters">
          {filterOrder.map((f) => (
            <button key={f} type="button" className={'bot-wizard-chip' + (filter === f ? ' on' : '')} aria-pressed={filter === f} onClick={() => setFilter(f)}>
              {f === 'all' ? t('bot.report.all') : `${statusMarks[f]} ${t(statusKeys[f])} ${counts[f]}`}
            </button>
          ))}
          <select className="dialog-field report-box-bot" value={handle ?? ''} aria-label={t('bot.report.bot')} onChange={(e) => setHandle(e.target.value || null)}>
            <option value="">{t('bot.report.allBots')}</option>
            {handles.map((h) => <option key={h} value={h}>@{h}</option>)}
          </select>
        </div>
      )}
      {note && <div className="report-box-note" role="status">{note}</div>}
      {rerunAsk && (
        <RerunConfirm report={rerunAsk.report} preview={rerunAsk.preview} busy={rerunning}
          onRun={() => rerunConfirmed(rerunAsk.report, rerunAsk.preview)} onCancel={() => setRerunAsk(null)} />
      )}
      <div className="report-box-body" ref={bodyRef}>
        {tab === 'bots' && briefing && !handle && <details className="report-card" open>
          <summary>{t('bot.report.digest')} · {new Date(briefing.at).toLocaleString()} · {briefing.rows.length}</summary>
          <ul>{briefing.rows.map(r => <li key={r.id}>@{r.handle} · {r.summary}</li>)}</ul>
        </details>}
        {tab === 'bots' && <details className="report-card">
          <summary>{t('bot.report.today')} · {days.find(d => d.key === 'today')?.shown.filter(r => r.status === 'report').length ?? 0}</summary>
          <label>{t('bot.report.digest')} <input type="time" value={digestTime} onChange={event => {
            const time = event.target.value;
            setDigestTime(time);
            if (!time) setBriefing(null);
            void bridge.call<boolean>('botReportDigest', { time }).then(ok => { if (!ok) loadReports(); }, loadReports);
          }} /></label>
          <ul>{days.find(d => d.key === 'today')?.shown.filter(r => r.status === 'report').map(r => <li key={r.id}>@{r.handle} · {r.summary}</li>)}</ul>
        </details>}
        {tab === 'bots' && shownProposals.length > 0 && (
          <section data-testid="proposals">
            <h4 className="report-day">{t('bot.proposal.section')}</h4>
            {shownProposals.map((p) => <ProposalCard key={p.id} proposal={p} busy={decidingProposal === p.id} onDecide={(apply) => decideProposal(p, apply)} />)}
          </section>
        )}
        {tab === 'events' && approvals.length > 0 && (
          <section data-testid="approvals">
            <h4 className="report-day">{t('automation.approvals.title')}</h4>
            {approvals.map((a) => <ApprovalCard key={a.id} approval={a} busy={deciding === a.id} paused={automationPaused} onDecide={(run) => decide(a, run)} />)}
          </section>
        )}
        {tab === 'events'
          ? (events === null ? <p className="bot-wizard-muted">…</p> : eventsByDay.length === 0 ? (approvals.length === 0 && <p className="bot-wizard-muted">{t('automation.events.empty')}</p>) : feedItems.length > VIRTUAL_LIST_THRESHOLD ? (
            <ReportFeedList items={feedItems} scrollRef={bodyRef} renderItem={renderFeedItem} />
          ) : eventsByDay.map((day) => (
            <section key={day.key}>
              <h4 className="report-day">{dayTitle(day.key)}</h4>
              {day.events.map((r) => (
                <EventCard key={r.id} record={r} expanded={open === r.id} onToggle={() => setOpen(open === r.id ? null : r.id)}
                  onReplay={(trigger) => replay(r, trigger)} onOpenUrl={openUrl} />
              ))}
            </section>
          )))
          : tab === 'general'
          ? (notices === null ? <p className="bot-wizard-muted">…</p> : noticeByDay.length === 0 ? <p className="bot-wizard-muted">{t('notice.empty')}</p> : feedItems.length > VIRTUAL_LIST_THRESHOLD ? (
            <ReportFeedList items={feedItems} scrollRef={bodyRef} renderItem={renderFeedItem} />
          ) : noticeByDay.map((day) => (
            <section key={day.key}>
              <h4 className="report-day">{dayTitle(day.key)}</h4>
              {day.notices.map(noticeCard)}
            </section>
          )))
          : (reports === null ? <p className="bot-wizard-muted">…</p> : days.length === 0 ? <p className="bot-wizard-muted">{t('bot.report.empty')}</p> : feedItems.length > VIRTUAL_LIST_THRESHOLD ? (
            <ReportFeedList items={feedItems} scrollRef={bodyRef} renderItem={renderFeedItem} />
          ) : days.map((day) => (
            <section key={day.key}>
              <h4 className="report-day">{dayTitle(day.key)}</h4>
              {dayCards(day.shown)}
              {day.quiet.length > 0 && (unfolded.includes(day.key) ? day.quiet.map(card) : (
                <button type="button" className="report-fold" onClick={() => setUnfolded([...unfolded, day.key])}>
                  ✅ {t('bot.report.quiet', { count: day.quiet.length, bots: [...new Set(day.quiet.map((r) => '@' + r.handle))].join(' ') })}
                </button>
              ))}
            </section>
          )))}
      </div>
    </aside>,
    document.body,
  );
}
