import { useId, useState } from 'react'
import { z } from 'zod'
import type { QuestionAnswer } from '../../mobile/src/api/types'
import { date, language, t, w, type Word } from './i18n'
import { Failure, label, pathId } from './protocol'
import type { Permission } from './sessions'
import { bytes, characters, Text, useTask, type Screen } from './ui'

const answer = z.object({ ok: z.literal(true) })
type Questions = NonNullable<Permission['questionnaire']>
type Choice =
  | { kind: 'permission'; allow: boolean }
  | { kind: 'answers'; answers: Record<string, QuestionAnswer> }
  | { kind: 'plan'; decision: 'cancel' | 'approveConfirmEach' }
  | { kind: 'plan'; decision: 'revise'; feedback: string }
type Controls = { disabled: boolean; send: (choice: Choice) => void }

export function Decision({
  screen,
  pending,
  sessionId,
  disabled,
}: {
  screen: Screen
  pending: Permission
  sessionId: string
  disabled: boolean
}) {
  const { desk, view } = screen
  const [finished, mark] = useState(false)
  const task = useTask()
  const locked = finished || disabled || task.busy || !view.info.access.respond
  function send({ kind, ...choice }: Choice) {
    if (locked) return
    void task.run(async (): Promise<Word> => {
      const path = '/m1/sessions/' + pathId(sessionId) + '/' + kind
      try {
        const reply = await desk.command(
          view,
          path,
          { requestId: pending.id, runId: pending.runId, ...choice },
          'respond',
        )
        mark(true)
        answer.parse(reply)
        return 'sentAnswer'
      } catch (error) {
        if (error instanceof Failure && ['gone', 'unknown', 'denied', 'revoked'].includes(error.reason)) mark(true)
        throw error
      }
    })
  }
  return (
    <article className="panel pad stack">
      <small>
        {label(view.host)} · {pending.toolName}
        {pending.receivedAt && ' · ' + date(pending.receivedAt)}
      </small>
      <h2>{pending.title}</h2>
      {pending.headline && <Text>{pending.headline}</Text>}
      {pending.summary && (
        <div>
          <small>{w('impact')}</small>
          <Text>{pending.summary}</Text>
        </div>
      )}
      {pending.plan ? (
        <Text>{pending.plan}</Text>
      ) : (
        pending.fields.map((field, i) => (
          <div key={i}>
            <small>{field.label}</small>
            <Text>{field.value}</Text>
          </div>
        ))
      )}
      {pending.antigravity?.actions.map((action, i) => (
        <div className="inset" key={i}>
          <Text>{action.displayName}</Text>
          {action.target && <Text>{action.target}</Text>}
        </div>
      ))}
      {/* Without a link what was being answered stays, with its controls off (MC-546). */}
      {!view.info.access.respond && view.kind === 'online' ? (
        <small>{w('hostOnly')}</small>
      ) : pending.questionnaire ? (
        <QuestionForm data={pending.questionnaire} disabled={locked} send={send} />
      ) : pending.plan ? (
        <Plan disabled={locked} send={send} />
      ) : pending.canAllow ? (
        <div className="stack">
          <small>{t('permission.bar.thisRequestOnly')}</small>
          <div className="actions">
            <button className="primary" disabled={locked} onClick={() => send({ kind: 'permission', allow: true })}>
              {t('permission.allowOnce')}
            </button>
            <button disabled={locked} onClick={() => send({ kind: 'permission', allow: false })}>
              {t('permission.deny')}
            </button>
          </div>
        </div>
      ) : (
        <small>{w('hostOnly')}</small>
      )}
      {view.kind === 'stored' && <small>{t('web.client.awayInbox')}</small>}
      {task.notice}
    </article>
  )
}

function Plan({ disabled, send }: Controls) {
  const [feedback, set] = useState('')
  const size = bytes(feedback.trim())
  const hintId = useId()
  return (
    <div className="stack">
      <small>{t('plan.card.hint')}</small>
      <label>
        {w('giveFeedback')}
        <textarea
          disabled={disabled}
          value={feedback}
          aria-describedby={hintId}
          onChange={(event) => set(event.target.value)}
        />
      </label>
      {/* People count characters; the computer's limit is 16384 bytes, so past it the counter says to shorten (MC-515). */}
      <small id={hintId} className={size > 16384 ? 'danger' : ''} role={size > 16384 ? 'alert' : undefined}>
        {w('chars', { count: characters(feedback.trim()).toLocaleString(language) })}
        {size > 16384 && ' · ' + w('textTooLong')}
      </small>
      {/* Why approving is off while there is feedback: it would be thrown away (MC-515). */}
      {size > 0 && <small>{w('planFeedbackHint', { revise: t('plan.card.revise') })}</small>}
      <div className="actions">
        <button
          className="primary"
          disabled={disabled || size > 0}
          onClick={() => send({ kind: 'plan', decision: 'approveConfirmEach' })}
        >
          {t('plan.card.approveConfirm')}
        </button>
        <button
          disabled={disabled || !size || size > 16384}
          onClick={() => send({ kind: 'plan', decision: 'revise', feedback: feedback.trim() })}
        >
          {t('plan.card.revise')}
        </button>
        <button disabled={disabled} onClick={() => send({ kind: 'plan', decision: 'cancel' })}>
          {t('plan.card.cancel')}
        </button>
      </div>
    </div>
  )
}

function QuestionForm({ data, disabled, send }: Controls & { data: Questions }) {
  const [values, set] = useState(() => data.questions.map((): QuestionAnswer => ({ selectedOptions: [] })))
  const change = (index: number, answer: QuestionAnswer) =>
    set(values.map((entry, i) => (i === index ? answer : entry)))
  const rows = data.questions.map((q, i) => {
    const value = values[i] ?? { selectedOptions: [] }
    const customText = value.customText?.trim()
    const selectedOptions = q.options.map((o) => o.label).filter((label) => value.selectedOptions.includes(label))
    const answer: QuestionAnswer = customText ? { customText, selectedOptions } : { selectedOptions }
    return { q, value, answer }
  })
  const answered = rows.filter(({ answer }) => answer.selectedOptions.length || answer.customText)
  const tooLong = answered.some(({ answer }) => bytes(answer.customText ?? '') > 8192)
  const partial = answered.length !== rows.length
  const canSend = !disabled && answered.length > 0 && !tooLong && (!partial || data.allowPartial)
  return (
    <div className="stack">
      {rows.map(({ q, value }, i) => (
        <fieldset className="stack" disabled={disabled} key={q.question}>
          <legend>{q.header}</legend>
          <Text>{q.question}</Text>
          <small>{t(q.multiSelect ? 'phone.questionnaire.multiple' : 'phone.questionnaire.single')}</small>
          {q.options.map((option) => (
            <label className="check" key={option.label}>
              <input
                type={q.multiSelect ? 'checkbox' : 'radio'}
                name={'question-' + i}
                checked={value.selectedOptions.includes(option.label)}
                onChange={(e) => {
                  const next = e.target.checked
                    ? [...value.selectedOptions, option.label]
                    : value.selectedOptions.filter((item) => item !== option.label)
                  change(i, q.multiSelect ? { ...value, selectedOptions: next } : { selectedOptions: [option.label] })
                }}
              />
              <span>
                {option.label}
                {option.description && <small>{option.description}</small>}
              </span>
            </label>
          ))}
          <label>
            {t('phone.questionnaire.customLabel', { header: q.header })}
            <textarea
              value={value.customText ?? ''}
              onChange={(e) =>
                change(i, {
                  selectedOptions: q.multiSelect ? value.selectedOptions : [],
                  customText: e.target.value,
                })
              }
            />
          </label>
        </fieldset>
      ))}
      {tooLong && <small role="alert">{w('questionSize')}</small>}
      <small>{t('phone.questionnaire.hintSubmit')}</small>
      <div className="actions">
        <button
          className="primary"
          disabled={!canSend}
          onClick={() =>
            send({
              kind: 'answers',
              answers: Object.fromEntries(answered.map(({ q, answer }) => [q.question, answer])),
            })
          }
        >
          {partial && data.allowPartial
            ? t('phone.questionnaire.partial', { count: String(answered.length), total: String(rows.length) })
            : t('phone.questionnaire.submit')}
        </button>
        <button disabled={disabled} onClick={() => send({ kind: 'permission', allow: false })}>
          {t('phone.questionnaire.cancel')}
        </button>
      </div>
    </div>
  )
}
