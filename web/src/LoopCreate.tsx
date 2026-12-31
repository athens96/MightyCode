// A new loop from the web, on the desktop's create sheet (loops/LoopCreateSheet.tsx) with the web's two steps: the computer proposes
// checks for the goal, then the loop starts with the ones chosen and with limits no higher than proposed.
import { useId, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { ServicesContext, type AppServices } from '../../native/windows/web/src/app/context'
import { DialogShell } from '../../native/windows/web/src/dialogs/DialogShell'
import { Icon } from '../../native/windows/web/src/icons/Icon'
import { LoopAfterFields } from '../../native/windows/web/src/loops/LoopAfterFields'
import { defaultAfter, type LoopAfter } from '../../native/windows/web/src/loops/model'
import { visible } from './deskPage'
import { deskWords as t } from './deskWords'
import { language, w } from './i18n'
import { draft, loop, type Draft } from './loopData'
import { Failure, label } from './protocol'
import { barred, useTask, type Screen, type Seed } from './ui'

const goalLimit = 20_000
type Sheet = { screen: Screen; services: AppServices; close: () => void }

export function LoopCreate({ screen, services, seed, close }: Sheet & { seed: Seed }) {
  const { view, desk } = screen
  const { workspaces } = view.data
  const [workspaceId, select] = useState((workspaces.find((item) => item.id === seed.workspaceId) ?? workspaces[0])?.id)
  const [agent, pick] = useState(view.info.agents[0])
  const [goal, edit] = useState(seed.goal ?? '')
  // The computer keeps its proposal for this link only: after another one it is asked again (MC-546).
  const [preview, setPreview] = useState<Draft & { epoch: number }>()
  const task = useTask()
  const goalId = useId()
  const hintId = useId()
  const workspace = workspaces.find((item) => item.id === workspaceId)
  const ready = view.info.access.execute && workspace && agent && view.info.agents.includes(agent)
  const trimmed = goal.trim()
  const error = trimmed.includes('\0')
    ? w('goalNull')
    : [...trimmed].length > goalLimit
      ? w('goalTooLong', { limit: goalLimit.toLocaleString(language) })
      : undefined
  const valid = !!trimmed && !error
  const review = () => {
    if (!ready || !valid) return
    void task.run(async () => {
      const reply = draft.parse(await desk.command(view, '/m1/loops/draft', { workspaceId, goal: trimmed }))
      if (reply.workspaceId !== workspaceId || reply.goal !== trimmed) throw new Failure('protocol')
      setPreview({ ...reply, epoch: view.epoch })
    })
  }
  if (preview?.epoch === view.epoch && ready)
    return (
      <Review
        screen={screen}
        services={services}
        close={close}
        preview={preview}
        agent={agent}
        workspace={workspace.name}
        back={() => setPreview(undefined)}
      />
    )
  return (
    <SheetFrame
      screen={screen}
      services={services}
      close={close}
      busy={task.busy}
      buttons={
        <button type="button" className="btn primary" disabled={task.busy || !ready || !valid} onClick={review}>
          {w('draft')}
        </button>
      }
    >
      <div className="loop-create-field">
        <span className="loop-create-label">{t('loop.ui.create.where')}</span>
        <div className="loop-create-target">
          <select
            className="dialog-field"
            aria-label={t('loop.ui.create.workspace')}
            value={workspaceId}
            disabled={task.busy}
            onChange={(e) => select(e.target.value)}
          >
            {workspaces.map((item) => (
              <option key={item.id} value={item.id}>
                {visible(item.name)}
              </option>
            ))}
          </select>
          <select
            className="dialog-field"
            aria-label={t('loop.ui.create.agent')}
            value={agent}
            disabled={task.busy}
            onChange={(e) => pick(e.target.value)}
          >
            {view.info.agents.map((item) => (
              <option key={item}>{item}</option>
            ))}
          </select>
        </div>
        <p className="loop-create-hint">{t('loop.ui.create.botNote')}</p>
      </div>
      <div className="loop-create-field">
        <label className="loop-create-label" htmlFor={goalId}>
          {t('loop.ui.create.goal')}
        </label>
        <textarea
          id={goalId}
          className="loop-create-textarea"
          data-autofocus
          value={goal}
          aria-invalid={error ? true : undefined}
          aria-describedby={valid ? undefined : hintId}
          disabled={task.busy}
          onChange={(e) => edit(e.target.value)}
          placeholder={t('loop.ui.create.goalPlaceholder')}
        />
        {!valid && (
          <p id={hintId} className={error ? 'loop-create-error' : 'loop-create-hint'} role={error ? 'alert' : undefined}>
            {error ?? t('loop.ui.create.goalRequired')}
          </p>
        )}
      </div>
      {view.kind === 'stored' && <p className="loop-create-hint">{barred(view)}</p>}
      {task.notice}
    </SheetFrame>
  )
}

type Frame = Sheet & { busy: boolean; buttons: ReactNode; children: ReactNode }
function SheetFrame({ screen, services, close, busy, buttons, children }: Frame) {
  const title = t('loop.ui.create.title')
  return createPortal(
    <ServicesContext.Provider value={services}>
      <DialogShell
        kind="sheet"
        width={560}
        closable
        label={title}
        title={title}
        subtitle={label(screen.view.host)}
        icon={<Icon name="refresh-cw" size={16} weight={2} />}
        busy={busy}
        onCancel={close}
        testId="loop-create-sheet"
        buttons={
          <>
            <button type="button" className="btn" disabled={busy} onClick={close}>
              {w('cancel')}
            </button>
            {buttons}
          </>
        }
      >
        <div className="loop-create">{children}</div>
      </DialogShell>
    </ServicesContext.Provider>,
    document.body,
  )
}

/** MC-578: what happens after the checks pass, as `/m1/loops/start` takes it (the desktop's buildWorkspaceLoopStartArgs). */
function afterInput({ lenses, rounds, judge, rubric, propose }: LoopAfter, usePoints: boolean) {
  const words = judge === 'off' ? '' : (rubric ?? '').trim()
  return {
    improve: rounds > 0 && lenses.length ? { lenses, rounds } : null,
    judge,
    ...(propose && propose !== 'off' ? { propose } : {}),
    ...(words ? { rubric: words } : {}),
    ...(usePoints ? {} : { usePoints: false }),
  }
}

type ReviewProps = Sheet & { preview: Draft; agent: string; workspace: string; back: () => void }
function Review({ screen, services, close, preview, agent, workspace, back }: ReviewProps) {
  const { view, desk, go } = screen
  const [chosen, choose] = useState(preview.criteria.filter((c) => c.level !== 'L1').map((c) => c.id))
  const [count, iterations] = useState(String(preview.limits.maxIterations))
  const [time, minutes] = useState(String(preview.limits.maxMinutes))
  const [cost, setCost] = useState(String(preview.limits.maxCostUsd))
  // An older app takes none of these choices: its loop starts as before.
  const improves = view.info.capabilities.includes('loopImprove')
  const [after, setAfter] = useState(defaultAfter)
  const [points, setPoints] = useState(true)
  const taught = improves ? (preview.usedPoints ?? []) : []
  const [consumed, consume] = useState(false)
  const task = useTask()
  const limits = { maxIterations: Number(count), maxMinutes: Number(time), maxCostUsd: Number(cost) }
  const inside = (value: number, max: number) => Number.isInteger(value) && value >= 1 && value <= max
  const valid =
    inside(limits.maxIterations, preview.limits.maxIterations) && inside(limits.maxMinutes, preview.limits.maxMinutes)
  const validCost =
    Number.isFinite(limits.maxCostUsd) && limits.maxCostUsd >= 0.1 && limits.maxCostUsd <= preview.limits.maxCostUsd
  const enabled = valid && validCost && chosen.length > 0 && !consumed && !task.busy
  const start = () => {
    if (!enabled) return
    consume(true)
    void task.run(async () => {
      const data = loop.parse(
        await desk.command(view, '/m1/loops/start', {
          workspaceId: preview.workspaceId,
          draftId: preview.id,
          agent,
          goal: preview.goal,
          criteria: chosen,
          limits,
          ...(improves ? afterInput(after, points) : {}),
        }),
      )
      if (data.workspaceId !== preview.workspaceId) throw new Failure('protocol')
      await desk.refresh(false)
      if (task.live()) go({ section: 'loops', id: data.id })
    })
  }
  const field = (name: string, value: string, max: number, change: (value: string) => void, more = {}) => (
    <label className="loop-create-limit">
      <span>{name}</span>
      <input
        className="dialog-field"
        type="number"
        min="1"
        max={max}
        value={value}
        disabled={consumed}
        onChange={(e) => change(e.target.value)}
        {...more}
      />
      <span>
        {'min' in more ? '0.10' : 1} – {max}
      </span>
    </label>
  )
  return (
    <SheetFrame
      screen={screen}
      services={services}
      close={close}
      busy={task.busy}
      buttons={
        <>
          <button type="button" className="btn" disabled={task.busy} onClick={back}>
            {w('editDraft')}
          </button>
          <button type="button" className="btn primary" disabled={!enabled} onClick={start}>
            {t(task.busy ? 'loop.ui.create.starting' : 'loop.ui.create.start')}
          </button>
        </>
      }
    >
      <div className="loop-create-field">
        <span className="loop-create-label">
          {visible(workspace)} · {agent}
        </span>
        <p className="loop-detail-goal" dir="auto">
          {visible(preview.goal)}
        </p>
      </div>
      <div className="loop-create-field">
        <span className="loop-create-label">{t('loop.ui.create.criteria')}</span>
        <p className="loop-create-hint">{w('draftPolicy')}</p>
        <div className="loop-create-criteria">
          {preview.criteria.map((c) => (
            <label key={c.id} className={'loop-create-criterion' + (chosen.includes(c.id) ? '' : ' off')}>
              <input
                type="checkbox"
                disabled={consumed}
                checked={chosen.includes(c.id)}
                onChange={(e) => choose(e.target.checked ? [...chosen, c.id] : chosen.filter((id) => id !== c.id))}
              />
              <span className="loop-create-criterion-main">
                <span>{visible(c.text)}</span>
                <span className="loop-create-criterion-sub">{w('checkLevel', { level: c.level })}</span>
              </span>
            </label>
          ))}
        </div>
        {!chosen.length && (
          <p className="loop-create-error" role="alert">
            {preview.criteria.length ? t('loop.ui.create.commandRequired') : w('noChecks')}
          </p>
        )}
      </div>
      <div className="loop-create-field">
        <span className="loop-create-label">{t('loop.ui.create.limits')}</span>
        <div className="loop-create-limits">
          {field(t('loop.ui.create.maxIterations'), count, preview.limits.maxIterations, iterations)}
          {field(t('loop.ui.create.maxMinutes'), time, preview.limits.maxMinutes, minutes)}
          {field(w('maxCost'), cost, preview.limits.maxCostUsd, setCost, { min: '0.1', step: 'any' })}
        </div>
        <p className="loop-create-hint">{t('loop.ui.create.maxMinutesHelp')}</p>
        {!validCost && (
          <p className="loop-create-error" role="alert">
            {w('costRange')}
          </p>
        )}
        {!valid && (
          <p className="loop-create-error" role="alert">
            {w('loopLimitError')}
          </p>
        )}
      </div>
      {taught.length > 0 && (
        <div className="loop-create-field" data-testid="loop-create-points">
          <label className="loop-create-lens">
            <input type="checkbox" checked={points} disabled={consumed} onChange={(e) => setPoints(e.target.checked)} />
            <span>{t('loop.ui.create.usePoints')}</span>
          </label>
          {points && (
            <ul className="loop-notes-list">
              {taught.map((one) => (
                <li key={one.id} className="loop-note-row">
                  <p className="loop-note-text">{visible(one.text)}</p>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      {improves && <LoopAfterFields after={after} busy={consumed} onChange={setAfter} />}
      <p className="loop-create-hint">{t('loop.ui.create.guardNote')}</p>
      {task.notice}
      {consumed && !task.busy && <p className="loop-create-hint">{w('loopDraftAgain')}</p>}
    </SheetFrame>
  )
}
