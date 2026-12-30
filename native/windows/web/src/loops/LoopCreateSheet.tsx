// MC-119: the loop create sheet (mockup 공통 ②), opened by the send button's ↻ 될 때까지 반복… entry,
// ⌥⌘Enter / Ctrl+Alt+Enter, or the sidebar 루프 tab's + 루프 시작 button.
import { useEffect, useMemo, useState } from 'react';
import { createPortal } from 'react-dom';
import { useServices, useStoreSelector } from '../app/context';
import { composing } from '../composer/keys';
import { VoiceFieldMic } from '../composer/VoiceInput';
import { insertDictatedText } from '../composer/voiceModel';
import { DialogLoading, DialogShell } from '../dialogs/DialogShell';
import { Icon } from '../icons/Icon';
import { usePageOverlay } from '../shell/overlay';
import type { WizardModel } from '../shell/botWizardRules';
import { openLoopCreateEvent, openLoopDetail, type OpenLoopCreateDetail } from './events';
import {
  addCustomCriterion, buildWorkspaceLoopStartArgs, criterionDetail, editDraftCriterionText, formFromDraft,
  autoJudge, defaultAfter, judgeName, lensWords, loopJudges, loopLenses, MAXIMUM_IMPROVE_ROUNDS, removeDraftCriterion, RUBRIC_CHARS, supportsLoopUsageLimitFallback, toggleDraftCriterion, toggleLens,
  type LoopAfter, type LoopDraftForm,
} from './model';
import { SavedLoopPoints, useLoopPoints } from './LoopPoints';
import { remoteLoopKey } from './remote';
import type { LoopRecord } from './types';
import './loops.css';

/** Mounted once in Shell: listens for openLoopCreateEvent and shows the sheet. */
export function LoopCreateHost() {
  const [open, setOpen] = useState<OpenLoopCreateDetail | null>(null);
  useEffect(() => {
    const show = (event: Event) => {
      const detail = (event as CustomEvent<OpenLoopCreateDetail | undefined>).detail;
      setOpen({ paneId: detail?.paneId, workspaceId: detail?.workspaceId, goal: detail?.goal ?? '', fromComposer: detail?.fromComposer === true });
    };
    window.addEventListener(openLoopCreateEvent, show);
    return () => window.removeEventListener(openLoopCreateEvent, show);
  }, []);
  return open
    ? (
      <LoopCreateSheet
        paneId={open.paneId}
        initialWorkspaceId={open.workspaceId}
        initialGoal={open.goal ?? ''}
        fromComposer={open.fromComposer === true}
        onClose={() => setOpen(null)}
      />
    )
    : null;
}

export function pickLoopAgent(agents: WizardModel['agents'], sourceProvider?: string | null): string {
  const picked =
    agents.find((a) => a.id === sourceProvider && a.available !== false)
    ?? agents.find((a) => a.id === 'claude' && a.available !== false)
    ?? agents.find((a) => a.available !== false)
    ?? agents[0];
  return picked?.id ?? 'claude';
}

/** MC-135: a loop starts in a workspace: it makes its own bot there, working in its own worktree. Opened from a pane, that pane's
 *  workspace and agent are chosen first and a started loop clears its composer text. */
export function LoopCreateSheet({ paneId, initialWorkspaceId, initialGoal, fromComposer = false, onClose }: {
  paneId?: string;
  initialWorkspaceId?: string;
  initialGoal: string;
  fromComposer?: boolean;
  onClose: () => void;
}) {
  const { t, bridge, store } = useServices();
  usePageOverlay(true);
  const source = useStoreSelector((state) => (paneId ? state.snapshot?.sessions.find((s) => s.id === paneId) : undefined));
  const [wizard, setWizard] = useState<WizardModel | null>(null);
  const [target, setTarget] = useState<{ workspaceId: string; agent: string; model: string } | null>(null);
  const [form, setForm] = useState<LoopDraftForm | null>(null);
  const [after, setAfter] = useState<LoopAfter>(defaultAfter);
  // MC-227: usage-limit continuation (only shown & sent when Settings › Labs switch is ON on a local workspace).
  const [freshContext, setFreshContext] = useState(false);
  const [usePoints, setUsePoints] = useState(true);
  const [fallbackOn, setFallbackOn] = useState(false);
  const [fallbackAgent, setFallbackAgent] = useState('auto');
  const labsHandoff = useStoreSelector((state) => state.snapshot?.usageLimitHandoff === true) || wizard?.usageLimitHandoff === true;
  const selectedWorkspace = useStoreSelector((state) =>
    target?.workspaceId ? state.snapshot?.workspaces.find((w) => w.id === target.workspaceId) : undefined,
  );
  const showUsageLimitFallback =
    labsHandoff && !selectedWorkspace?.ssh && !selectedWorkspace?.remote && supportsLoopUsageLimitFallback(target?.agent);
  const fallbackCandidates = (wizard?.agents ?? []).filter(
    (a) => supportsLoopUsageLimitFallback(a.id) && a.id !== target?.agent && a.available !== false && a.signedIn === true,
  );
  // MC-130: a check of one's own in three fields, not `name=command`.
  const [custom, setCustom] = useState({ description: '', command: '', folder: '' });
  const [cmdError, setCmdError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [draftFailed, setDraftFailed] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // MC-293: a connected computer's shared workspaces (the remote mirror's): a loop started in one runs on that computer.
  const mirrorLines = useStoreSelector((state) => (state.shell?.workspaces ?? [])
    .filter((w) => w.mirror && w.server)
    .map((w) => [w.id, w.name, w.remoteHost ?? '', w.server ?? ''].join('\t'))
    .join('\n'));
  const mirrorWorkspaces = useMemo(() => (mirrorLines ? mirrorLines.split('\n') : []).map((line) => {
    const [id = '', name = '', host = '', connectionId = ''] = line.split('\t');
    return { id, name, host, connectionId };
  }), [mirrorLines]);
  const remoteTarget = mirrorWorkspaces.find((w) => w.id === target?.workspaceId) ?? null;

  // The workspaces and agents (the bot wizard's lists), then the first choice: the given workspace, the source pane's, the active one.
  useEffect(() => {
    let live = true;
    void bridge.call<WizardModel>('botWizard').then(
      (model) => {
        if (!live) return;
        setWizard(model);
        const known = (id: string | null | undefined) =>
          (id && (model.workspaces.some((w) => w.id === id) || mirrorWorkspaces.some((w) => w.id === id)) ? id : null);
        const workspaceId = known(initialWorkspaceId) ?? known(source?.workspaceId) ?? known(model.activeWorkspace) ?? model.workspaces[0]?.id ?? '';
        const agent = pickLoopAgent(model.agents, source?.provider);
        setTarget({ workspaceId, agent, model: source && source.provider === agent ? source.model ?? '' : '' });
      },
      (failure: unknown) => {
        if (live) setDraftFailed(failure instanceof Error ? failure.message : String(failure));
      },
    );
    return () => { live = false; };
    // The first choice is made once (the source pane read then); later picks are the person's.
  }, [bridge]);

  // MC-526: the project's saved points; a connected computer keeps its own and gives them itself.
  const points = useLoopPoints(remoteTarget ? '' : target?.workspaceId ?? '');
  const hasPoints = !remoteTarget && points.answer !== null && points.answer.points.length > 0;

  // The criteria proposed from the chosen workspace's folder; another workspace proposes again, keeping the goal and limits.
  const workspaceId = target?.workspaceId ?? '';
  const remoteDraft = remoteTarget !== null;
  useEffect(() => {
    if (!workspaceId) return;
    let live = true;
    // MC-293: a connected computer's workspace proposes its criteria from its own folder, there.
    void bridge.call<LoopRecord>(remoteDraft ? 'remoteLoopDraft' : 'loopDraft', { workspaceId, goal: initialGoal }).then(
      (draft) => {
        if (!live) return;
        setDraftFailed(null);
        setForm((before) => {
          const next = formFromDraft(draft, before?.goal ?? initialGoal);
          if (!before) return next;
          // Preserve custom user-added criteria alongside the newly drafted workspace criteria.
          const usedIds = new Set(next.criteria.map((c) => c.id));
          let seq = next.criteria.length + 1;
          const customKept = before.criteria
            .filter((c) => c.custom)
            .map((c) => {
              if (!usedIds.has(c.id)) {
                usedIds.add(c.id);
                return c;
              }
              while (usedIds.has(`cmd-${seq}`)) seq += 1;
              const id = `cmd-${seq}`;
              usedIds.add(id);
              return { ...c, id };
            });
          return {
            ...next,
            criteria: [...next.criteria, ...customKept],
            maxIterations: before.maxIterations,
            maxMinutes: before.maxMinutes,
          };
        });
      },
      (failure: unknown) => {
        if (live) setDraftFailed(failure instanceof Error ? failure.message : String(failure));
      },
    );
    return () => { live = false; };
  }, [bridge, workspaceId, initialGoal, remoteDraft]);

  const addCommand = () => {
    if (!form) return;
    const res = addCustomCriterion(form, custom);
    if (!res.ok) {
      setCmdError(t(res.errorKey));
      return;
    }
    setForm(res.form);
    setCustom({ description: '', command: '', folder: '' });
    setCmdError(null);
    setError(null);
  };

  const start = async () => {
    if (!form || busy) return;
    if (!target) return;
    // MC-573: a connected computer's start takes no proposals from here.
    const built = buildWorkspaceLoopStartArgs(target, form, remoteTarget ? { ...after, propose: 'off' } : after, showUsageLimitFallback && fallbackOn ? fallbackAgent : null, freshContext, !hasPoints || usePoints);
    if (!built.ok) {
      setError(t(built.errorKey));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      // MC-293: in a connected computer's workspace the loop is started there, and runs there.
      const started = await bridge.call<LoopRecord>(remoteTarget ? 'remoteLoopStart' : 'loopStart', built.args);
      // The composer's text became the goal: it is cleared. A sheet opened from the loop tab leaves the pane's draft alone.
      if (paneId && fromComposer && initialGoal.trim() !== '') store.dispatch({ kind: 'fill', paneId, text: '', append: false });
      onClose();
      if (started?.id) openLoopDetail(remoteTarget ? remoteLoopKey(remoteTarget.connectionId, started.id) : started.id, true);
    } catch (failure) {
      // Show the host's error string verbatim as it comes.
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  };

  const body = draftFailed ? (
    <div className="loop-create-error" role="alert" data-testid="loop-create-error">{draftFailed}</div>
  ) : !form ? (
    <DialogLoading rows={3} />
  ) : (
    <div className="loop-create" data-testid="loop-create-form">
      {wizard && target && (
        <div className="loop-create-field">
          <span className="loop-create-label">{t('loop.ui.create.where')}</span>
          <div className="loop-create-target">
            <select
              className="dialog-field"
              data-testid="loop-create-workspace"
              value={target.workspaceId}
              disabled={busy}
              aria-label={t('loop.ui.create.workspace')}
              onChange={(event) => { setTarget({ ...target, workspaceId: event.target.value }); setError(null); }}
            >
              {wizard.workspaces.map((w) => <option key={w.id} value={w.id}>{w.name}</option>)}
              {mirrorWorkspaces.map((w) => (
                <option key={w.id} value={w.id}>{`${w.name} · ${t('remote.mirror.server', { name: w.host })}`}</option>
              ))}
            </select>
            <select
              className="dialog-field"
              data-testid="loop-create-agent"
              value={target.agent}
              disabled={busy}
              aria-label={t('loop.ui.create.agent')}
              onChange={(event) => {
                const nextAgent = event.target.value;
                setTarget({ ...target, agent: nextAgent, model: '' });
                if (!supportsLoopUsageLimitFallback(nextAgent)) {
                  setFallbackOn(false);
                  setFallbackAgent('auto');
                } else if (fallbackAgent === nextAgent) {
                  setFallbackAgent('auto');
                }
              }}
            >
              {wizard.agents.map((a) => (
                <option key={a.id} value={a.id} disabled={a.available === false}>{a.label}</option>
              ))}
            </select>
            {(wizard.agents.find((a) => a.id === target.agent)?.models.length ?? 0) > 0 && (
              <select
                className="dialog-field"
                data-testid="loop-create-model"
                value={target.model}
                disabled={busy}
                aria-label={t('loop.ui.create.model')}
                onChange={(event) => setTarget({ ...target, model: event.target.value })}
              >
                <option value="">{t('loop.ui.create.modelDefault')}</option>
                {wizard.agents.find((a) => a.id === target.agent)?.models.map((m) => <option key={m.value} value={m.value}>{m.label}</option>)}
              </select>
            )}
          </div>
          <p className="loop-create-hint" data-testid="loop-create-bot-note">{t('loop.ui.create.botNote')}</p>
          {remoteTarget && (
            <p className="loop-create-hint" data-testid="loop-create-remote-note">{t('loop.ui.remote.runsThere', { host: remoteTarget.host })}</p>
          )}
        </div>
      )}
      <div className="loop-create-field">
        <div className="loop-create-label-row">
          <label className="loop-create-label" htmlFor="loop-create-goal">{t('loop.ui.create.goal')}</label>
          <VoiceFieldMic
            fieldId="loop-goal"
            paneId={paneId}
            disabled={busy}
            testId="loop-goal-mic"
            onDictated={(spoken) => {
              setForm((prev) => (prev ? { ...prev, goal: insertDictatedText(prev.goal, spoken).text } : prev));
              setError(null);
            }}
          />
        </div>
        <textarea
          id="loop-create-goal"
          className="loop-create-textarea"
          data-testid="loop-create-goal"
          data-autofocus
          value={form.goal}
          placeholder={t('loop.ui.create.goalPlaceholder')}
          disabled={busy}
          onChange={(event) => { setForm({ ...form, goal: event.target.value }); setError(null); }}
        />
      </div>

      <div className="loop-create-field">
        <span className="loop-create-label">{t('loop.ui.create.criteria')}</span>
        <div className="loop-create-criteria">
          {form.criteria.map((c) => (
            <div key={c.id} className={'loop-create-criterion' + (c.enabled ? '' : ' off')} data-testid="loop-create-criterion">
              <input
                type="checkbox"
                checked={c.enabled}
                disabled={busy}
                aria-label={c.text}
                onChange={() => { setForm(toggleDraftCriterion(form, c.id)); setError(null); }}
              />
              <div className="loop-create-criterion-main">
                <input
                  type="text"
                  className="loop-create-criterion-text"
                  value={c.text}
                  disabled={busy}
                  aria-label={t('loop.ui.create.criterionText')}
                  onChange={(event) => setForm(editDraftCriterionText(form, c.id, event.target.value))}
                />
                {criterionDetail(c, t) !== '' && (
                  <span className="loop-create-criterion-sub" data-testid="loop-create-criterion-detail">
                    <span className="mono loop-create-criterion-cmd">{criterionDetail(c, t)}</span>
                  </span>
                )}
              </div>
              {c.custom && (
                <button
                  type="button"
                  className="icon-button"
                  disabled={busy}
                  title={t('loop.ui.create.removeCriterion')}
                  aria-label={t('loop.ui.create.removeCriterion')}
                  onClick={() => setForm(removeDraftCriterion(form, c.id))}
                >
                  <Icon name="x" size={12} />
                </button>
              )}
            </div>
          ))}
        </div>
        <div className="loop-create-add" data-testid="loop-create-add">
          <span className="loop-create-add-title">{t('loop.ui.create.addCommand')}</span>
          <input
            type="text"
            className="dialog-field"
            data-testid="loop-create-add-description"
            value={custom.description}
            disabled={busy}
            placeholder={t('loop.ui.create.addDescription')}
            aria-label={t('loop.ui.create.addDescription')}
            onChange={(event) => { setCustom({ ...custom, description: event.target.value }); setCmdError(null); }}
          />
          <div className="loop-create-add-row">
            <input
              type="text"
              className="dialog-field mono"
              data-testid="loop-create-cmd-input"
              value={custom.command}
              disabled={busy}
              placeholder={t('loop.ui.create.addCommandField')}
              aria-label={t('loop.ui.create.addCommandField')}
              onChange={(event) => { setCustom({ ...custom, command: event.target.value }); setCmdError(null); }}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !composing(event)) {
                  event.preventDefault();
                  addCommand();
                }
              }}
            />
            <input
              type="text"
              className="dialog-field mono loop-create-add-folder"
              data-testid="loop-create-add-folder"
              value={custom.folder}
              disabled={busy}
              placeholder={t('loop.ui.create.addFolder')}
              aria-label={t('loop.ui.create.addFolder')}
              onChange={(event) => { setCustom({ ...custom, folder: event.target.value }); setCmdError(null); }}
            />
            <button type="button" className="btn" data-testid="loop-create-cmd-add" disabled={busy || custom.command.trim().length === 0} onClick={addCommand}>
              {t('loop.ui.create.addCommandButton')}
            </button>
          </div>
        </div>
        {cmdError && <div className="loop-create-error" role="alert">{cmdError}</div>}
      </div>

      <label className="loop-create-lens">
        <input type="checkbox" data-testid="loop-create-fresh-context" checked={freshContext}
          disabled={busy} onChange={(event) => setFreshContext(event.currentTarget.checked)} />
        <span>{t('loop.ui.create.freshContext')}</span>
      </label>
      {hasPoints && (
        <div className="loop-create-field" data-testid="loop-create-points">
          <label className="loop-create-lens">
            <input type="checkbox" data-testid="loop-create-use-points" checked={usePoints}
              disabled={busy} onChange={(event) => setUsePoints(event.currentTarget.checked)} />
            <span>{t('loop.ui.create.usePoints')}</span>
          </label>
          {usePoints && <SavedLoopPoints points={points} />}
        </div>
      )}
      <LoopAfterFields after={after} busy={busy} onChange={setAfter} agents={remoteTarget ? undefined : wizard?.agents} working={target?.agent}
        proposes={!remoteTarget} />

      {showUsageLimitFallback && (
        <div className="loop-create-field" data-testid="loop-create-fallback">
          <label className="loop-create-lens">
            <input
              type="checkbox"
              data-testid="loop-create-fallback-toggle"
              checked={fallbackOn}
              disabled={busy}
              onChange={(event) => setFallbackOn(event.target.checked)}
            />
            <span>{t('loop.ui.fallback.toggle')}</span>
          </label>
          {fallbackOn && (
            <div className="loop-create-limits">
              <label className="loop-create-limit">
                <span>{t('loop.ui.fallback.agent')}</span>
                <select
                  className="dialog-field"
                  data-testid="loop-create-fallback-agent"
                  value={fallbackAgent}
                  disabled={busy}
                  onChange={(event) => setFallbackAgent(event.target.value)}
                >
                  <option value="auto">{t('loop.ui.fallback.auto')}</option>
                  {fallbackCandidates.map((a) => (
                    <option key={a.id} value={a.id}>{a.label}</option>
                  ))}
                </select>
              </label>
            </div>
          )}
          <p className="loop-create-hint">
            {fallbackOn && fallbackCandidates.length === 0 ? t('loop.ui.fallback.noneReady') : t('loop.ui.fallback.hint')}
          </p>
        </div>
      )}

      <div className="loop-create-field">
        <span className="loop-create-label">{t('loop.ui.create.limits')}</span>
        <div className="loop-create-limits">
          <label className="loop-create-limit">
            <span>{t('loop.ui.create.maxIterations')}</span>
            <input
              className="dialog-field"
              inputMode="numeric"
              data-testid="loop-create-max-iterations"
              value={form.maxIterations}
              disabled={busy}
              onChange={(event) => setForm({ ...form, maxIterations: event.target.value })}
            />
          </label>
          <label className="loop-create-limit">
            <span title={t('loop.ui.create.maxMinutesHelp')}>{t('loop.ui.create.maxMinutes')}</span>
            <input
              className="dialog-field"
              inputMode="numeric"
              data-testid="loop-create-max-minutes"
              value={form.maxMinutes}
              disabled={busy}
              onChange={(event) => setForm({ ...form, maxMinutes: event.target.value })}
            />
          </label>
        </div>
      </div>

      <p className="loop-create-hint">{t('loop.ui.create.guardNote')}</p>
      {error && <div className="loop-create-error" role="alert" data-testid="loop-create-error">{error}</div>}
    </div>
  );

  const buttons = (
    <>
      <button type="button" className="btn" disabled={busy} onClick={onClose}>{t('loop.ui.create.cancel')}</button>
      {!draftFailed && (
        <button type="button" className="btn primary" data-testid="loop-create-start" disabled={busy || !form || !target?.workspaceId} onClick={() => void start()}>
          {busy ? t('loop.ui.create.starting') : t('loop.ui.create.start')}
        </button>
      )}
    </>
  );

  return createPortal(
    <DialogShell
      kind="sheet"
      width={560}
      closable
      label={t('loop.ui.create.title')}
      title={t('loop.ui.create.title')}
      icon={<Icon name="refresh-cw" size={16} weight={2} />}
      busy={busy}
      onCancel={onClose}
      testId="loop-create-sheet"
      backdrop={{ 'data-page-overlay': '' }}
      buttons={buttons}
    >
      {body}
    </DialogShell>,
    document.body,
  );
}

/** MC-137, MC-138, MC-573: who looks at the work besides the agent that does it, whether they propose better ways, and what happens once
 *  the criteria pass. `agents`: this computer's, to say which one 자동 asks (absent: another computer's loop, whose agents are not known here). */
export function LoopAfterFields({ after, busy, onChange, agents, working = '', proposes = true }: {
  after: LoopAfter;
  busy: boolean;
  onChange: (after: LoopAfter) => void;
  agents?: WizardModel['agents'];
  working?: string;
  proposes?: boolean;
}) {
  const { t } = useServices();
  const propose = after.propose ?? 'off';
  const nameOf = (id: string) => agents?.find((a) => a.id === id)?.label ?? judgeName(id);
  const first = agents ? autoJudge(agents, working) : null;
  const judgeWords = (id: string) => {
    const known = agents?.find((a) => a.id === id);
    if (known?.available === false) return t('loop.ui.create.judgeNotInstalled', { agent: nameOf(id) });
    return id === working ? t('loop.ui.create.judgeWorking', { agent: nameOf(id) }) : nameOf(id);
  };
  return (
    <>
      <div className="loop-create-field" data-testid="loop-create-review">
        <span className="loop-create-label">{t('loop.ui.create.review')}</span>
        <div className="loop-create-limits">
          <label className="loop-create-limit">
            <span>{t('loop.ui.create.judge')}</span>
            <select
              className="dialog-field"
              data-testid="loop-create-judge"
              value={after.judge}
              disabled={busy}
              onChange={(event) => onChange({ ...after, judge: event.target.value })}
            >
              <option value="auto">
                {first === null ? t('loop.ui.create.judgeAuto')
                  : t(first === working ? 'loop.ui.create.judgeAutoSame' : 'loop.ui.create.judgeAutoNamed', { agent: nameOf(first) })}
              </option>
              {loopJudges.map((j) => (
                <option key={j.id} value={j.id} disabled={agents?.find((a) => a.id === j.id)?.available === false}>{judgeWords(j.id)}</option>
              ))}
              <option value="off">{t('loop.ui.create.judgeOff')}</option>
            </select>
          </label>
          {proposes && (
            <label className="loop-create-limit">
              <span>{t('loop.ui.create.propose')}</span>
              <select
                className="dialog-field"
                data-testid="loop-create-propose"
                value={propose}
                disabled={busy}
                onChange={(event) => onChange({ ...after, propose: event.target.value as LoopAfter['propose'] })}
              >
                <option value="ask">{t('loop.ui.create.proposeAsk')}</option>
                <option value="auto">{t('loop.ui.create.proposeAuto')}</option>
                <option value="off">{t('loop.ui.create.proposeOff')}</option>
              </select>
            </label>
          )}
        </div>
        {proposes && propose !== 'off' && <p className="loop-create-hint" data-testid="loop-create-propose-note">{t('loop.ui.create.proposeNote')}</p>}
        {after.judge !== 'off' && <p className="loop-create-hint" data-testid="loop-create-judge-note">{t('loop.ui.create.judgeNote')}</p>}
        {after.judge !== 'off' && (
          <>
            <div className="loop-create-label-row">
              <label className="loop-create-after-title" htmlFor="loop-create-rubric">{t('loop.ui.create.rubric')}</label>
              <VoiceFieldMic
                fieldId="loop-rubric"
                disabled={busy}
                testId="loop-rubric-mic"
                onDictated={(spoken) => onChange({ ...after, rubric: insertDictatedText(after.rubric ?? '', spoken, null, null, RUBRIC_CHARS).text })}
              />
            </div>
            <textarea
              id="loop-create-rubric"
              className="loop-create-textarea"
              data-testid="loop-create-rubric"
              value={after.rubric ?? ''}
              maxLength={RUBRIC_CHARS}
              placeholder={t('loop.ui.create.rubricPlaceholder')}
              disabled={busy}
              onChange={(event) => onChange({ ...after, rubric: event.target.value })}
            />
            <p className="loop-create-hint">{t('loop.ui.create.rubricNote')}</p>
          </>
        )}
      </div>
      <div className="loop-create-field" data-testid="loop-create-after">
        <span className="loop-create-label">{t('loop.ui.create.after')}</span>
        <div className="loop-create-lenses" role="group" aria-label={t('loop.ui.create.improve')}>
          <span className="loop-create-after-title">{t('loop.ui.create.improve')}</span>
          {loopLenses.map((lens) => (
            <label key={lens} className="loop-create-lens">
              <input
                type="checkbox"
                data-testid={'loop-create-lens-' + lens}
                checked={after.lenses.includes(lens)}
                disabled={busy || after.rounds === 0}
                onChange={() => onChange(toggleLens(after, lens))}
              />
              <span>{lensWords(lens, t)}</span>
            </label>
          ))}
        </div>
        <div className="loop-create-limits">
          <label className="loop-create-limit">
            <span>{t('loop.ui.create.improveRounds')}</span>
            <select
              className="dialog-field"
              data-testid="loop-create-improve-rounds"
              value={String(after.rounds)}
              disabled={busy}
              onChange={(event) => onChange({ ...after, rounds: Number(event.target.value) })}
            >
              <option value="0">{t('loop.ui.create.improveOff')}</option>
              {Array.from({ length: MAXIMUM_IMPROVE_ROUNDS }, (_, i) => i + 1).map((n) => (
                <option key={n} value={String(n)}>{t('loop.ui.create.improveRoundsOption', { n })}</option>
              ))}
            </select>
          </label>
        </div>
        {after.rounds > 0 && after.lenses.length > 0 && <p className="loop-create-hint">{t('loop.ui.create.improveNote')}</p>}
      </div>
    </>
  );
}
