// MC-546: a pane or loop that ran when the computer last answered, drawn without one: it says it was running, and no clock counts on
// for something this page cannot see. What reads a clock does so from a start time, so the start time of what runs is left out.
import type { Bots } from './botData'
import type { Session, State } from './protocol'
import type { Flow } from './flowData'
import type { Loop } from './loopData'

type Timed = { startedAt?: number; endedAt?: number }
const stop = <T extends Timed>(row: T): T => (row.endedAt === undefined ? { ...row, startedAt: undefined } : row)

export function stillFlow(flow: Flow): Flow {
  const { blocks, inputs } = flow.mighty
  return {
    ...flow,
    mighty: {
      ...flow.mighty,
      blocks: Object.fromEntries(
        Object.entries(blocks).map(([id, block]) => {
          const card = block.flow?.card
          return [id, card?.running ? { ...block, flow: { ...block.flow, card: { ...card, startedAt: undefined } } } : block]
        }),
      ),
      inputs: inputs && {
        ...inputs,
        animations: false,
        ...(inputs.progress && {
          progress: Object.fromEntries(
            Object.entries(inputs.progress).map(([id, one]) => [
              id,
              {
                ...one,
                rows: one.rows.map((row) => ({ ...stop(row), ...(row.members && { members: row.members.map(stop) }) })),
                ...(one.background && { background: one.background.map(stop) }),
                ...(one.now && { now: { text: one.now.text } }),
              },
            ]),
          ),
        }),
      },
    },
  }
}

/** The loop's time as it stood `at` that moment. */
export function stillLoop(loop: Loop, at: number): Loop {
  if (loop.state !== 'running') return loop
  const since = Date.parse((loop.activeMinutes === undefined ? loop.startedAt : loop.activeAt) ?? '')
  const ran = Number.isNaN(since) ? 0 : Math.max(0, at - since) / 60_000
  return {
    ...loop,
    activeMinutes: (loop.activeMinutes ?? 0) + ran,
    activeAt: undefined,
    progress: loop.progress && {
      ...loop.progress,
      since: '',
      checks: loop.progress.checks?.map((check) => ({ ...check, startedAt: undefined })),
    },
  }
}

// A request to answer is only true while the computer waits for it. Kept, it would be read, or answered, after it was settled.
const tones = { completed: 'done', error: 'err', stopped: 'stop', idle: 'idle', running: 'run' } as const
export function calm({ hostOnly, computerPermissions: _computer, waiting: _waiting, ...session }: Session): Session {
  const asked = hostOnly || session.pendingPermissions + session.pendingQuestions > 0 || session.row?.tone === 'wait'
  const { row } = session
  return {
    ...session,
    pendingPermissions: 0,
    pendingQuestions: 0,
    // Its last words may be the question itself.
    preview: asked ? undefined : session.preview,
    row: row && {
      ...row,
      wait: undefined,
      ...(asked ? { tone: tones[session.status], meta: row.agentLabel ?? session.provider } : {}),
      child: row.child?.tone === 'wait' ? { ...row.child, word: '', tone: 'idle' } : row.child,
    },
  }
}

// A dropped link can leave a live snapshot on screen. Apply the same rule to the
// sidebar as to the encrypted copy. Open forms keep their own (disabled) details.
export function stillState(state: State): State {
  return { ...state, sessions: state.sessions.map(calm) }
}

export function stillBots({ bots, ...rest }: Bots): Bots {
  return { ...rest, approvals: [], bots: bots.map((bot) => (bot.state === 'needsYou' ? { ...bot, state: 'idle', detail: undefined } : bot)) }
}
