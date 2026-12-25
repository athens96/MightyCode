// MC-546: a pane or loop that ran when the computer last answered, drawn without one: it says it was running, and no clock counts on
// for something this page cannot see. What reads a clock does so from a start time, so the start time of what runs is left out.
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
