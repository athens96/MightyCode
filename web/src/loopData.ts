import { z } from 'zod'
import type { MobileLoopLimits } from '../../mobile/src/api/types'
import { useRead, type Screen } from './ui'
import { t } from './i18n'

const id = z.string().min(1)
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
  evidence: z.object({ summary: z.string() }).nullish(),
})
export const draft = z.object({ id, workspaceId: id, goal: id, criteria: criterion.array(), limits })
export type Draft = z.infer<typeof draft>
const iteration = z.object({
  n: z.int(),
  runId: z.string().nullish(),
  outcome: z.enum(['running', 'passed', 'failed', 'stopped']),
  startedAt: z.string(),
  failed: z.string().array(),
  changedFiles: z.number(),
  added: z.number(),
  removed: z.number(),
})
export const loop = draft.extend({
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
})
const list = z.object({ enabled: z.boolean(), loops: loop.array() })
export type Loop = z.infer<typeof loop>
const round = z.object({
  runId: z.string(),
  asked: z.string(),
  answer: z.string(),
  live: z.boolean(),
  more: z.number(),
  said: z.array(z.object({ text: z.string() })),
  plan: z.array(z.object({ status: z.string(), text: z.string() })),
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
export type Round = z.infer<typeof round>
export function useLoops(screen: Screen) {
  const { info, data } = screen.view
  const supported = info.capabilities.includes('loops')
  return {
    supported,
    control: info.capabilities.includes('loopControl'),
    ...useRead(screen, supported ? '/m1/loops' : undefined, data.loopsRevision, list),
  }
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
