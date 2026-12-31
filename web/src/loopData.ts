import { useMemo } from 'react'
import { z } from 'zod'
import type { MobileLoopLimits } from '../../mobile/src/api/types'
import { stillLoop } from './away'
import { useRead, type Read, type Screen } from './ui'
import { t } from './i18n'

const id = z.string().min(1)
// MC-522: what the desktop's screens show besides, sent by a newer app only. One this page cannot read counts as not sent.
const extra = <T>(schema: z.ZodType<T>) => schema.optional().catch(undefined)
const text = z.string().nullish()
const limits = z.object({
  maxIterations: z.int().positive(),
  maxMinutes: z.int().positive(),
  maxCostUsd: z.number().positive(),
}) satisfies z.ZodType<MobileLoopLimits>
const criterion = z.object({
  id,
  text: z.string(),
  level: z.string(),
  status: z.enum(['pending', 'passed', 'failed']),
  evidence: z.object({ summary: z.string(), level: extra(z.string()), at: extra(text), durationMs: extra(z.number().nullish()) }).nullish(),
})
const points = z.array(z.object({ id, text: z.string() }))
const start = z.object({ id, workspaceId: id, goal: id, criteria: criterion.array(), limits })
// MC-578: with the saved points the loop would be given, from an app that lets the browser leave them out.
export const draft = start.extend({ usedPoints: extra(points) })
export type Draft = z.infer<typeof draft>
const iteration = z.object({
  n: z.int(),
  runId: z.string().nullish(),
  kind: extra(z.string()),
  finishedAt: extra(text),
  costUsd: extra(z.number()),
  flaky: extra(z.string().array()),
  outcome: z.enum(['running', 'passed', 'failed', 'stopped']),
  startedAt: z.string(),
  failed: z.string().array(),
  changedFiles: z.number(),
  added: z.number(),
  removed: z.number(),
})
const guard = z.object({
  protectedFiles: z.number(),
  touched: z.string().array(),
  testsAtStart: z.number(),
  testsNow: z.number(),
  skipsAdded: z.number(),
  flags: z.string().array(),
  unavailable: extra(z.boolean()),
  unavailableReason: extra(z.string()),
})
const improvement = z.object({
  round: z.number(),
  lens: z.string(),
  runId: text,
  startedAt: z.string(),
  finishedAt: text,
  outcome: z.string(),
  changedFiles: z.number(),
  added: z.number(),
  removed: z.number(),
  costUsd: z.number(),
  failed: extra(z.string().array()),
  flags: extra(z.string().array()),
  proposal: extra(text),
})
// MC-573: the better ways another agent proposed, and what the person said to each.
const proposal = z.object({
  id,
  stage: z.string(),
  round: z.number(),
  at: z.string(),
  title: z.string(),
  why: z.string(),
  change: z.string(),
  others: extra(z.string().array()),
  sources: extra(z.array(z.object({ name: z.string(), url: extra(text), lesson: z.string() }))),
  status: z.string(),
  auto: extra(z.boolean()),
  decidedAt: extra(text),
})
const ask = z.object({ stage: z.string(), round: z.number(), at: z.string(), outcome: z.string(), agent: extra(text), model: extra(text) })
const proposals = z.object({ autoAccept: extra(z.boolean()), items: extra(proposal.array()), asks: extra(ask.array()) })
const judgement = z.object({
  at: z.string(),
  verdict: z.string(),
  reason: z.string().default(''),
  agent: text,
  model: text,
  sameAgent: extra(z.boolean()),
  costUsd: z.number(),
})
const progress = z.object({
  step: z.string(),
  since: z.string(),
  agent: extra(z.string()),
  checks: extra(
    z.array(
      z.object({
        id: z.string(),
        state: z.string(),
        startedAt: extra(z.string()),
        durationMs: extra(z.number()),
        summary: extra(z.string()),
      }),
    ),
  ),
})
// MC-526: the one thing a finished loop taught, for the person to save or drop.
const nextPoint = z.object({
  at: z.string(),
  state: z.enum(['nothing', 'proposed', 'saved', 'dropped']),
  situation: extra(z.string()),
  action: extra(z.string()),
  agent: extra(text),
  evidence: extra(
    z.array(
      z.object({
        kind: z.enum(['judge', 'improvement', 'criterion']),
        n: z.number(),
        criterion: extra(text),
        text: z.string(),
        times: z.number().default(1),
      }),
    ),
  ),
})
export const loop = start.extend({
  paneId: z.string(),
  title: z.string(),
  workspace: z.string().optional(),
  state: z.enum(['paused', 'running', 'passed', 'failed', 'stopped']),
  phase: z.string(),
  iterations: iteration.array(),
  costUsd: z.number(),
  finishedAt: z.string().nullish(),
  startedAt: z.string().nullish(),
  pauseReason: z.string().nullish(),
  stopReason: z.string().nullish(),
  pausing: z.boolean().optional(),
  agentNotes: z
    .array(z.object({ id, from: z.string(), text: z.string(), at: z.string(), delivered: z.boolean().optional() }))
    .optional(),
  bot: extra(text),
  progress: extra(progress.nullish()),
  baseCommit: extra(text),
  baseline: extra(z.object({ at: z.string(), passed: z.string().array(), failed: z.string().array() }).nullish()),
  requireNewTest: extra(z.boolean()),
  guard: extra(guard),
  improve: extra(z.object({ lenses: z.enum(['security', 'correctness', 'performance', 'ux']).array(), rounds: z.number() }).nullish()),
  improvements: extra(improvement.array()),
  improveEnd: extra(text),
  proposals: extra(proposals.nullish()),
  nextLoopPoint: extra(nextPoint.nullish()),
  usedPoints: extra(points),
  judge: extra(text),
  judgements: extra(judgement.array()),
  stopDetail: extra(z.object({ reason: z.string(), phase: z.string(), iteration: z.number().nullish(), returnedRound: z.number().nullish() }).nullish()),
  mergedCommit: extra(text),
  mergedBaseBranch: extra(text),
  completedAt: extra(text),
  activeMinutes: extra(z.number()),
  activeAt: extra(text),
  limitResetsAt: extra(text),
})
const list = z.object({ enabled: z.boolean(), loops: loop.array() })
export type Loop = z.infer<typeof loop>
const round = z.object({
  runId: z.string(),
  asked: z.string(),
  answer: z.string(),
  live: z.boolean(),
  more: z.number(),
  said: z.array(z.object({ text: z.string(), at: extra(z.string()) })),
  plan: z.array(
    z.object({
      status: z.string(),
      text: z.string(),
      files: extra(z.number()),
      startedAt: extra(z.string()),
      endedAt: extra(z.string()),
    }),
  ),
  uses: extra(z.record(z.string(), z.number())),
  helpers: extra(z.array(z.object({ title: z.string(), status: z.string() }))),
  files: z.array(
    z.object({
      path: z.string(),
      oldPath: z.string().optional(),
      status: z.string(),
      added: z.number().optional(),
      removed: z.number().optional(),
    }),
  ),
  checks: z.array(
    z.object({ id: z.string(), summary: z.string(), passed: z.boolean().optional(), durationMs: z.number() }),
  ),
})
export const rounds = z.object({ rounds: z.record(z.string(), round), live: round.nullish() })
export type Rounds = z.infer<typeof rounds>
export type LoopRead = Read<z.infer<typeof list>> & { supported: boolean; control: boolean }
/** The loops, read once for the whole frame (`screen.loops`). */
export function useLoops(screen: Screen): LoopRead {
  const { info, data } = screen.view
  const at = screen.view.kind === 'stored' ? screen.view.at : undefined
  const supported = info.capabilities.includes('loops')
  const own = useRead(screen, supported && !screen.loops ? '/m1/loops' : undefined, data.loopsRevision, list)
  const shown = useMemo(
    () => (own.data && at !== undefined ? { ...own.data, loops: own.data.loops.map((loop) => stillLoop(loop, at)) } : own.data),
    [own.data, at],
  )
  return screen.loops ?? { supported, control: info.capabilities.includes('loopControl'), ...own, data: shown }
}
export function loopStatus(item: Loop) {
  return t('loop.ui.state.' + (item.pausing ? 'pausing' : item.state))
}
export function loopReason(item: Loop) {
  const kind = item.stopReason ? 'stop' : item.pauseReason ? 'pause' : 'phase'
  const code = item.stopReason || item.pauseReason || item.phase
  const key = 'loop.ui.' + kind + '.' + code
  const reason = t(key)
  return reason === key ? code : reason
}
