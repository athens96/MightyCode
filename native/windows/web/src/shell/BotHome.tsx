// MC-144: the bot home: a panel at the window's right edge (the 알림 함's place) about one bot: what waits for the person, its
// schedules and triggers (what comes next first) with 지금 실행 and a switch, and its last runs with why each went as it did. Its head
// says what it is doing, its permission and what it spent today; its notices and its sleep are turned there. Opened from a bot row's
// menu. The host's bot_home.rs makes the model and does what is asked.
import { useCallback, useEffect, useState } from 'react';
import { useServices, useStoreSelector } from '../app/context';
import { useOffers } from '../app/offers';
import { Icon } from '../icons/Icon';
import {
  exampleKeys, headLine, isHome, jobLine, lastWords, metricsLine, nowCards, overBudget, phaseKeys, runDots, runLine, runPhase, skipOffer, spentWords, stepsLine,
  type BotHomeModel, type DryRunResult,
} from './botHomeRules';
import { DryRunResultCard, SnapshotChangesBox } from './botSafetyParts';
import { naturalWhen, scheduleWords } from './botTime';
import { usePageOverlay } from './overlay';
import './reportBox.css';
import './botHome.css';
import { BotThread } from './BotThread';
import { JobChecksView } from './BotJobChecks';
import { OnceWaitingView, revealEntry } from './OnceRequests';
import { RerunConfirm } from './ReportBox';
import { rerunConfirmArgs, type RerunPreview } from './reportRules';
import { openUsageReport } from './usageOpen';

/** The event that opens it: its detail the bot's pane. */
export const openBotHomeEvent = 'mighty:open-bot-home';
export function openBotHome(pane: string) {
  window.dispatchEvent(new CustomEvent<string>(openBotHomeEvent, { detail: pane }));
}

export interface BotHomeActions {
  onRun: (key: string) => void;
  /** MC-179: run a read-only Dry Run preview for a job. */
  onDryRun?: (key: string) => void;
  /** MC-179: run a job once for real straight from its Dry Run result. */
  onRunOnce?: (key: string) => void;
  /** MC-179: revert a non-Git folder snapshot from a run result card. */
  onRevert?: (snapshotId: string) => void;
  onTurn: (key: string, on: boolean) => void;
  /** MC-188: turn a just-made bot's jobs on. */
  onEnable?: (keys: string[]) => void;
  onDecide: (id: string, run: boolean) => void;
  onMute?: (on: boolean) => void;
  onSleep: (on: boolean) => void;
  onResume?: () => void;
  onSettings?: () => void;
  /** MC-176: fill the bot's input with a guide sentence to change schedules/rules in plain words. */
  onEditByWords?: () => void;
  /** MC-177: duplicate this bot or export it as a `.mightybot.json` recipe. */
  onCopy?: () => void;
  onExportRecipe?: () => void;
  onOpenPane: (pane: string) => void;
  onOpenUrl: (url: string) => void;
  /** MC-442: put an example sentence in the bot's input (nothing is sent). */
  onExample?: (text: string) => void;
  /** MC-440: 이번만 건너뛰기 for the coming fire `at` of a job, or (`undo`) the skip taken back. */
  onSkipOnce?: (key: string, at: string, undo: boolean) => void;
  /** MC-440: 이 요청 취소 for one run waiting for its turn. */
  onCancelWaiting?: (record: string) => void;
  /** MC-447: 이 부탁만 취소 for one one-time request (its trigger's key). */
  onCancelOnce?: (key: string) => void;
  /** MC-447: the chat a one-time request was asked in, at its question. */
  onOpenQuestion?: (pane: string, entry: string | null) => void;
  /** MC-441: 다시 실행 of a run that could not start (its record): what it would start comes first, nothing runs yet. */
  onRerun?: (record: string) => void;
  /** MC-441: the person's yes to that preview. */
  onRerunConfirm?: (record: string) => void;
  onRerunCancel?: () => void;
  /** MC-492: 사용 내역 보기: the usage report (what was spent today, by workspace, model and agent). */
  onUsage?: () => void;
  onClose?: () => void;
}

/** The panel's contents. `busy` is the job or approval an answer is awaited for. */
export function BotHomeView({
  home,
  note,
  busy,
  actions,
  thread,
  reports,
  dryRun = null,
  onDismissDryRun,
  rerun = null,
}: {
  home: BotHomeModel;
  note: string | null;
  busy: string | null;
  actions: BotHomeActions;
  thread?: React.ReactNode;
  /** Its reports under its runs: the web client's, which has no report box (MC-522). */
  reports?: React.ReactNode;
  dryRun?: DryRunResult | null;
  onDismissDryRun?: () => void;
  /** MC-441: the 다시 실행 asked for (its record) and what the host says it would start. */
  rerun?: { record: string; preview: RerunPreview } | null;
}) {
  const { t } = useServices();
  const offers = useOffers();
  const now = nowCards(home);
  // MC-440: the skip asked for and not yet confirmed (a job's key); its words say what it skips and what stays.
  const [confirmSkip, setConfirmSkip] = useState<string | null>(null);
  return (
    <>
      <header className="report-box-head bot-home-head">
        <Icon name="bot" size={15} />
        <b>@{home.handle}</b>
        <span className="report-card-job">{[home.agent, home.workspace ?? ''].filter(Boolean).join(' · ')}</span>
        <span className="spacer" />
        {actions.onCopy && <button type="button" className="icon-button" title={t('bot.menu.copy')} aria-label={t('bot.menu.copy')} data-testid="bot-home-copy" onClick={actions.onCopy}><Icon name="copy" size={13} /></button>}
        {actions.onExportRecipe && <button type="button" className="icon-button" title={t('bot.menu.exportRecipe')} aria-label={t('bot.menu.exportRecipe')} data-testid="bot-home-export" onClick={actions.onExportRecipe}><Icon name="share-2" size={13} /></button>}
        {actions.onSettings && <button type="button" className="icon-button" title={t('bot.menu.edit')} aria-label={t('bot.menu.edit')} data-testid="bot-home-settings" onClick={actions.onSettings}><Icon name="settings" size={13} /></button>}
        {actions.onClose && <button type="button" className="icon-button" title={t('common.close')} aria-label={t('common.close')} data-testid="bot-home-close" onClick={actions.onClose}><Icon name="x" size={13} /></button>}
      </header>
      <div className="bot-home-facts" data-testid="bot-home-line">
        <span>{headLine(home, t)}</span>
        {typeof home.spent === 'number' && <span>{spentWords(home, t)}</span>}
        {/* MC-492: past today's budget (it only warns): what was spent, in the usage report. */}
        {overBudget(home) && actions.onUsage && (
          <button type="button" className="link-button" data-testid="bot-home-usage" onClick={actions.onUsage}>{t('botHome.usage')}</button>
        )}
        {home.permission && <span className={home.wide ? 'tone-text-wait' : ''}>{t('bot.dialog.permission')}: {home.permission}</span>}
      </div>
      {home.paused && (
        <div className="report-box-note bot-home-paused" data-testid="bot-home-paused">
          <span>{t('automation.paused.banner')}</span>
          {actions.onResume && <button type="button" className="btn" onClick={actions.onResume}>{t('automation.paused.resume')}</button>}
        </div>
      )}
      {note && <p className="report-box-note" role="status" data-testid="bot-home-note">{note}</p>}
      <div className="report-box-body">
        {home.approvals.length > 0 && (
          <section data-testid="bot-home-needs">
            <h3 className="report-day">{t('botHome.needsYou')}</h3>
            {home.approvals.map((a) => (
              <article key={a.id} className="report-card">
                <div className="report-card-head approval-head">
                  <span className="tone-dot dot-wait" aria-hidden="true" />
                  <b>{a.name}</b>
                  <span className="report-card-job">{a.subject}</span>
                </div>
                {a.title && <p className="report-summary">{a.title}</p>}
                <p className="bot-home-line">{a.what}</p>
                {a.preview && <p className="bot-home-line">{a.preview}</p>}
                {a.url && <button type="button" className="link-button" title={a.url} onClick={() => actions.onOpenUrl(a.url!)}>{t('bot.report.event')}</button>}
                <div className="report-actions">
                  <button type="button" className="btn primary" disabled={busy === a.id || home.paused || offers.off('automationApprovalDecide', a.id)} onClick={() => actions.onDecide(a.id, true)}>{t('automation.approvals.run')}</button>
                  <button type="button" className="btn" disabled={busy === a.id || offers.off('automationApprovalDecide', a.id)} onClick={() => actions.onDecide(a.id, false)}>{t('automation.approvals.skip')}</button>
                </div>
              </article>
            ))}
          </section>
        )}
        {/* MC-442: what stands now: the request, where it is and why, and the one thing to do (none while waiting is all). */}
        {now.length > 0 && (
          <section data-testid="bot-home-now">
            <h3 className="report-day">{t('botHome.now.title')}</h3>
            {now.map(({ run, phase, action, jobKey, cancellable, usage }) => (
              <article key={run.id} className="report-card" data-testid="bot-home-now-card" data-phase={phase}>
                <div className="report-card-head">
                  <span className={'tone-dot ' + runDots[run.state]} aria-hidden="true" />
                  <b>{run.name}</b>
                  <span className="spacer" />
                  <span className="report-status" data-testid="bot-home-now-phase">{t(phaseKeys[phase])}</span>
                </div>
                {run.why && <p className="bot-home-line">{t('botHome.now.why', { why: run.why })}</p>}
                {cancellable && actions.onCancelWaiting && (
                  <div className="report-actions">
                    <span className="bot-home-line">{t('botHome.cancel.what')}</span>
                    <span className="spacer" />
                    <button type="button" className="btn" disabled={busy === run.id} data-testid="bot-home-now-cancel" onClick={() => actions.onCancelWaiting!(run.id)}>{t('botHome.cancel')}</button>
                  </div>
                )}
                {(action || (usage && actions.onUsage)) && (
                  <div className="report-actions">
                    {action === 'answer' && run.pane && <button type="button" className="btn primary" disabled={offers.off('selectSession', run.pane)} data-testid="bot-home-now-answer" onClick={() => actions.onOpenPane(run.pane!)}>{t('bot.report.answer')}</button>}
                    {action === 'open' && run.pane && <button type="button" className="btn" disabled={offers.off('selectSession', run.pane)} data-testid="bot-home-now-open" onClick={() => actions.onOpenPane(run.pane!)}>{t('bot.report.open')}</button>}
                    {action === 'runAgain' && jobKey && actions.onRerun && <button type="button" className="btn" disabled={busy === run.id || home.paused || rerun?.record === run.id} data-testid="bot-home-now-run" onClick={() => actions.onRerun!(run.id)}>{t('bot.report.rerun')}</button>}
                    {/* MC-492: it could not start past the day's budget: what was spent. */}
                    {usage && actions.onUsage && <button type="button" className="btn" data-testid="bot-home-now-usage" onClick={actions.onUsage}>{t('botHome.usage')}</button>}
                  </div>
                )}
                {/* MC-441: as in the report box, 다시 실행 says what it starts and what changed or blocks it, and runs only on a yes. */}
                {rerun?.record === run.id && (
                  <RerunConfirm report={{ handle: home.handle }} preview={rerun.preview} busy={busy === run.id}
                    onRun={() => actions.onRerunConfirm?.(run.id)} onCancel={() => actions.onRerunCancel?.()} />
                )}
              </article>
            ))}
          </section>
        )}
        {/* MC-447: its one-time requests: what each waits for and its looks, or how it ended. */}
        {home.once && home.once.length > 0 && (
          <section data-testid="bot-home-once">
            <h3 className="report-day">{t('botOnce.wait.title')}</h3>
            {home.once.map((card) => (
              <OnceWaitingView key={card.key} card={card} busy={busy === card.key}
                onCancel={actions.onCancelOnce ? () => actions.onCancelOnce!(card.key) : undefined}
                onOpenQuestion={card.chatAlive && actions.onOpenQuestion ? () => actions.onOpenQuestion!(card.pane, card.entry ?? null) : undefined}
                onOpenUrl={actions.onOpenUrl} />
            ))}
          </section>
        )}
        {thread}
        {/* MC-442: nothing asked yet: sentences to pick and change before sending. */}
        {!home.onboarding && home.runs?.length === 0 && actions.onExample && (
          <section data-testid="bot-home-examples">
            <h3 className="report-day">{t('botHome.examples.title')}</h3>
            <p className="bot-home-line">{t('botHome.examples.hint')}</p>
            <div className="report-actions">
              {exampleKeys.map((key) => (
                <button key={key} type="button" className="btn" data-testid="bot-home-example" onClick={() => actions.onExample!(t(key))}>{t(key)}</button>
              ))}
            </div>
          </section>
        )}
        {/* MC-188: a bot just made (every job off, nothing run yet): what it saw where it works, and whether to turn its jobs on. */}
        {home.onboarding && actions.onEnable && (
          <section data-testid="bot-home-onboarding">
            <h3 className="report-day">{t('botHome.onboarding.title')}</h3>
            <article className="report-card">
              <div className="report-card-head"><span className="tone-dot dot-done" aria-hidden="true" /><b>{home.onboarding.greeting}</b></div>
              <ul className="bot-home-facts-list">{home.onboarding.facts.map((fact) => <li key={fact}>{fact}</li>)}</ul>
              <ul className="bot-home-facts-list">{home.onboarding.jobs.map((job) => <li key={job.key}>{job.name} · {job.schedule ? scheduleWords(job.what, t) : job.what}</li>)}</ul>
              <p className="bot-home-line">{home.onboarding.ask}</p>
              <div className="report-actions">
                <button type="button" className="btn primary" disabled={busy === 'onboarding'} data-testid="bot-home-onboarding-on"
                  onClick={() => actions.onEnable!(home.onboarding!.jobs.map((job) => job.key))}>{t('botHome.onboarding.on')}</button>
              </div>
            </article>
          </section>
        )}
        {/* MC-183: how its runs went over the last 7 and 30 days. */}
        {home.metrics && home.metrics.length > 0 && (
          <section data-testid="bot-home-metrics">
            <h3 className="report-day">{t('botHome.metrics.title')}</h3>
            {home.metrics.map((m) => (
              <p key={m.days} className="bot-home-line" data-testid="bot-home-metrics-row"><b>{t('botHome.metrics.window', { days: m.days })}</b> · {metricsLine(m, t)}</p>
            ))}
          </section>
        )}
        <section data-testid="bot-home-jobs">
          <div className="bot-home-section-head">
            <h3 className="report-day">{t('botHome.upcoming')}</h3>
            {actions.onEditByWords && (
              <button type="button" className="link-button" data-testid="bot-home-edit-by-words" onClick={actions.onEditByWords}>
                {t('bot.editByWords.button')}
              </button>
            )}
          </div>
          {home.jobs.length === 0 && <p className="bot-home-empty">{t('botHome.noJobs')}</p>}
          {home.jobs.map((job) => (
            <article key={job.key} className="report-card" data-testid="bot-home-job">
              <div className="report-card-head">
                {job.last && <span className={'tone-dot ' + runDots[job.last.state]} role="img" aria-label={lastWords(job.last, t)} title={lastWords(job.last, t)} />}
                <b>{job.name}</b>
                <span className="spacer" />
                {job.own
                  ? (
                    <label className="bot-home-switch" title={t('botHome.switchHelp')}>
                      <input type="checkbox" checked={job.enabled} disabled={busy === job.key || offers.off('botHomeJob', job.key)} aria-label={job.name} onChange={(event) => actions.onTurn(job.key, event.target.checked)} />
                      {t(job.enabled ? 'botHome.on' : 'botHome.off')}
                    </label>
                  )
                  : <span className="report-card-job">.mighty.yaml</span>}
              </div>
              <p className="bot-home-line">{jobLine(job, t)}</p>
              {/* MC-445: whether a quiet day was nothing new or a time it could not look. */}
              {job.checks && <JobChecksView checks={job.checks} t={t} />}
              {(() => {
                // MC-440: 이번만 건너뛰기: the coming fire alone, said before it is done; a skipped one says so and can be taken back.
                const offer = actions.onSkipOnce ? skipOffer(job) : null;
                if (!offer) return null;
                const when = naturalWhen(offer.at, t) || offer.at;
                if (offer.kind === 'undo') {
                  return (
                    <div className="report-actions" data-testid="bot-home-skipped">
                      <span className="bot-home-line">{t('botHome.skipOnce.done', { at: when, name: job.name })}</span>
                      <span className="spacer" />
                      <button type="button" className="btn" disabled={busy === job.key} data-testid="bot-home-skip-undo" onClick={() => actions.onSkipOnce!(job.key, offer.at, true)}>{t('botHome.skipOnce.undo')}</button>
                    </div>
                  );
                }
                return confirmSkip === job.key ? (
                  <div className="report-actions" data-testid="bot-home-skip-confirm">
                    <span className="bot-home-line">{t('botHome.skipOnce.what', { at: when, name: job.name })}</span>
                    <span className="spacer" />
                    <button type="button" className="btn primary" disabled={busy === job.key} data-testid="bot-home-skip-yes" onClick={() => { setConfirmSkip(null); actions.onSkipOnce!(job.key, offer.at, false); }}>{t('botHome.skipOnce')}</button>
                    <button type="button" className="btn" onClick={() => setConfirmSkip(null)}>{t('bot.dialog.cancel')}</button>
                  </div>
                ) : null;
              })()}
              <div className="report-actions">
                <button type="button" className="btn" disabled={!job.runnable || busy === job.key || offers.off('botHomeRun', job.key)} data-testid="bot-home-run" title={t('botHome.runNow.help')} onClick={() => actions.onRun(job.key)}>{t('automation.jobs.runNow')}</button>
                {actions.onSkipOnce && skipOffer(job)?.kind === 'skip' && confirmSkip !== job.key && (
                  <button type="button" className="btn" disabled={busy === job.key} data-testid="bot-home-skip" onClick={() => setConfirmSkip(job.key)}>{t('botHome.skipOnce')}</button>
                )}
                {actions.onDryRun && (
                  <button
                    type="button"
                    className="btn"
                    disabled={job.canDryRun === false || busy !== null}
                    data-testid="bot-home-dry-run"
                    onClick={() => actions.onDryRun!(job.key)}
                  >
                    {busy === `dry:${job.key}` ? t('bot.dryRun.running') : t('bot.dryRun.button')}
                  </button>
                )}
              </div>
              {dryRun && dryRun.jobKey === job.key && (
                <DryRunResultCard
                  result={dryRun}
                  busy={busy !== null}
                  enableLabel={job.own && !job.enabled ? t('bot.dryRun.enableSchedule') : null}
                  onExecute={() => {
                    onDismissDryRun?.();
                    if (actions.onRunOnce) actions.onRunOnce(job.key);
                    else actions.onRun(job.key);
                  }}
                  onEnableSchedule={job.own && !job.enabled ? () => {
                    onDismissDryRun?.();
                    actions.onTurn(job.key, true);
                  } : undefined}
                  onDismiss={onDismissDryRun}
                  testIdPrefix="bot-home-dry-run"
                />
              )}
            </article>
          ))}
        </section>
        {home.runs && <section data-testid="bot-home-runs">
          <h3 className="report-day">{t('botHome.runs')}</h3>
          {home.runs.length === 0 && <p className="bot-home-empty">{t('automation.history.empty')}</p>}
          {home.runs.map((run) => (
            <article key={run.id} className="report-card" data-testid="bot-home-run-row">
              <div className="report-card-head">
                <span className={'tone-dot ' + runDots[run.state]} aria-hidden="true" />
                <b>{run.name}</b>
                <span className="report-card-job" data-testid="bot-home-run-phase">{t(phaseKeys[runPhase(run)])}</span>
                <span className="spacer" />
                {run.url && <button type="button" className="link-button" title={run.url} onClick={() => actions.onOpenUrl(run.url!)}>{t('botHome.result')}</button>}
                {run.pane && <button type="button" className="link-button" disabled={offers.off('selectSession', run.pane)} onClick={() => actions.onOpenPane(run.pane!)}>{t('notice.go')}</button>}
              </div>
              <p className="bot-home-line">{runLine(run)}</p>
              {run.steps && run.steps.length > 0 && <p className="bot-home-line bot-home-steps" data-testid="bot-home-steps">{stepsLine(run.steps)}</p>}
              {run.snapshot && (
                <SnapshotChangesBox
                  snapshot={run.snapshot}
                  busy={busy === `revert:${run.snapshot.id}`}
                  onRevert={actions.onRevert}
                  testIdPrefix="bot-home-snapshot"
                />
              )}
            </article>
          ))}
        </section>}
        {reports}
      </div>
      <footer className="bot-home-foot">
        {actions.onMute && <label className="bot-home-switch"><input type="checkbox" checked={home.muted} data-testid="bot-home-mute" onChange={(event) => actions.onMute!(event.target.checked)} />{t('botHome.mute')}</label>}
        <label className="bot-home-switch"><input type="checkbox" checked={home.asleep} disabled={offers.off('botSleep')} data-testid="bot-home-sleep" onChange={(event) => actions.onSleep(event.target.checked)} />{t('bot.menu.sleep')}</label>
      </footer>
    </>
  );
}

/** Mounted once in the shell: shows the panel while it is open. */
export function BotHomeHost() {
  const [pane, setPane] = useState<string | null>(null);
  useEffect(() => {
    const show = (event: Event) => setPane((event as CustomEvent<string>).detail || null);
    window.addEventListener(openBotHomeEvent, show);
    return () => window.removeEventListener(openBotHomeEvent, show);
  }, []);
  const close = useCallback(() => setPane(null), []);
  return pane ? <BotHome key={pane} pane={pane} onClose={close} /> : null;
}

function BotHome({ pane, onClose }: { pane: string; onClose: () => void }) {
  const { t, bridge, store } = useServices();
  usePageOverlay(true);
  const [home, setHome] = useState<BotHomeModel | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [dryRun, setDryRun] = useState<DryRunResult | null>(null);
  const [rerun, setRerun] = useState<{ record: string; preview: RerunPreview } | null>(null);
  // Read again whenever something it shows may have moved.
  const version = useStoreSelector((state) => state.shell?.eventInboxVersion ?? 0);
  const approvals = useStoreSelector((state) => state.shell?.automationApprovals ?? 0);
  const paused = useStoreSelector((state) => state.shell?.automationPaused ?? false);
  const row = useStoreSelector((state) => JSON.stringify(state.shell?.bots?.find((bot) => bot.id === pane) ?? null));
  const load = useCallback(() => {
    void bridge.call<unknown>('botHome', { paneId: pane }).then((value) => { if (isHome(value)) setHome(value); else onClose(); }, () => onClose());
  }, [bridge, pane, onClose]);
  useEffect(load, [load, version, approvals, paused, row]);
  useEffect(() => {
    const key = (event: KeyboardEvent) => { if (event.key === 'Escape') onClose(); };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [onClose]);
  if (!home) return null;
  const ask = (id: string, method: string, args: Record<string, unknown>, done: string | null) => {
    setBusy(id);
    void bridge.call<{ ok?: boolean; error?: string; note?: string }>(method, args)
      .then((answer) => setNote(answer?.error ?? answer?.note ?? done), () => setNote(t('automation.retry.gone')))
      .finally(() => { setBusy(null); load(); });
  };
  const plain = (method: string, args: Record<string, unknown>) => { void bridge.call(method, args).then(load, load); };
  const openPane = (id: string) => {
    if (!store.getState().snapshot?.sessions.some((s) => s.id === id)) {
      setNote(t('notice.paneGone'));
      return;
    }
    store.dispatch({ kind: 'choose', paneId: id });
    void bridge.call('selectSession', { id }).catch(() => {});
    onClose();
  };
  const runDryRun = (key: string) => {
    setBusy(`dry:${key}`);
    setNote(null);
    void bridge.call<DryRunResult>('botHomeDryRun', { paneId: pane, key })
      .then((answer) => {
        if (answer?.error) { setNote(answer.error); return; }
        if (answer?.ok) setDryRun(answer);
        else setNote(t('bot.dryRun.failed'));
      }, () => setNote(t('bot.dryRun.failed')))
      .finally(() => setBusy(null));
  };
  return (
    <aside className="report-box bot-home" role="dialog" data-page-overlay="" aria-label={t('botHome.title', { handle: home.handle })} data-testid="bot-home">
      <BotHomeView
        thread={<BotThread key={pane} pane={pane} handle={home.handle} />}
        home={home}
        note={note}
        busy={busy}
        dryRun={dryRun}
        onDismissDryRun={() => setDryRun(null)}
        rerun={rerun}
        actions={{
          onRun: (key) => ask(key, 'botHomeRun', { paneId: pane, key }, null),
          onDryRun: runDryRun,
          onRunOnce: (key) => ask(key, 'botHomeRun', { paneId: pane, key, once: true }, null),
          onRevert: (snapshotId) => ask(`revert:${snapshotId}`, 'botSnapshotRevert', { snapshotId }, null),
          onTurn: (key, on) => ask(key, 'botHomeJob', { paneId: pane, key, on }, null),
        onEnable: (keys) => {
          setBusy('onboarding');
          void Promise.all(keys.map((key) => bridge.call('botHomeJob', { paneId: pane, key, on: true }))).then(() => {}, () => setNote(t('automation.retry.gone'))).finally(() => { setBusy(null); load(); });
        },
        onDecide: (id, run) => ask(id, 'automationApprovalDecide', { id, run }, null),
        onMute: (on) => plain('botMute', { paneId: pane, on }),
        onSleep: (on) => plain('botSleep', { paneId: pane, asleep: on }),
        onResume: () => plain('botsPause', { on: false }),
        onSettings: () => { onClose(); plain('paneBot', { paneId: pane }); },
        onEditByWords: () => {
          const prompt = t('bot.editByWords.prompt', { handle: home.handle });
          store.dispatch({ kind: 'choose', paneId: pane });
          void bridge.call('selectSession', { id: pane }).catch(() => {});
          store.dispatch({ kind: 'fill', paneId: pane, text: prompt });
          onClose();
        },
        onCopy: () => {
          setBusy('copy');
          void bridge.call<{ paneId?: string; handle?: string; error?: string }>('botCopy', { paneId: pane })
            .then((answer) => {
              if (answer?.error) { setNote(answer.error); return; }
              if (answer?.paneId) {
                store.dispatch({ kind: 'choose', paneId: answer.paneId });
                void bridge.call('selectSession', { id: answer.paneId }).catch(() => {});
                window.dispatchEvent(new CustomEvent<string>('mighty:show-bot', { detail: answer.paneId }));
                onClose();
              }
            }, () => setNote(t('bot.wizard.notMade')))
            .finally(() => setBusy(null));
        },
        onExportRecipe: () => {
          setBusy('export');
          void bridge.call<{ ok?: boolean; note?: string; error?: string; cancelled?: boolean }>('botExportRecipe', { paneId: pane })
            .then((answer) => {
              if (answer?.cancelled) return;
              setNote(answer?.error ?? answer?.note ?? null);
            }, () => setNote(t('bot.recipe.exportFailed')))
            .finally(() => setBusy(null));
        },
        onOpenPane: openPane,
        onOpenUrl: (url) => { void bridge.call('openUrl', { url }).catch(() => {}); },
        onSkipOnce: (key, at, undo) => ask(key, 'botHomeSkipOnce', { paneId: pane, key, at, undo }, undo ? null : t('botHome.skipOnce.noted')),
        onCancelWaiting: (record) => ask(record, 'botHomeCancelWaiting', { paneId: pane, record }, t('botHome.cancel.done')),
        onCancelOnce: (key) => ask(key, 'botOnceCancel', { paneId: pane, key }, null),
        onRerun: (record) => {
          setNote(null);
          void bridge.call<RerunPreview>('botHomeRerunPreview', { paneId: pane, record }).then(
            (preview) => {
              if (!preview || preview.error) setNote(preview?.error ?? t('automation.retry.gone'));
              else setRerun({ record, preview: { ...preview, changes: preview.changes ?? [], blocked: preview.blocked ?? [] } });
            },
            () => setNote(t('automation.retry.gone')),
          );
        },
        onRerunConfirm: (record) => {
          const shown = rerun?.record === record ? rerun.preview : {};
          setRerun(null);
          ask(record, 'botHomeRerun', rerunConfirmArgs({ paneId: pane, record }, shown), t('bot.report.rerunStarted', { handle: home.handle }));
        },
        onRerunCancel: () => setRerun(null),
        onUsage: () => { openUsageReport(); onClose(); },
        onOpenQuestion: (target, entry) => { openPane(target); revealEntry(target, entry); },
        onExample: (text) => {
          store.dispatch({ kind: 'choose', paneId: pane });
          void bridge.call('selectSession', { id: pane }).catch(() => {});
          store.dispatch({ kind: 'fill', paneId: pane, text });
          onClose();
        },
        onClose,
      }} />
    </aside>
  );
}
