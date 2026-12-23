import { z } from 'zod'
import { useRead, type Read, type Screen } from './ui'

// MC-522: what the desktop's bot home shows besides, sent by a newer app only. One this page cannot read counts as not sent.
const extra = <T>(schema: z.ZodType<T>) => schema.optional().catch(undefined)
const runState = z.enum(['running', 'blocked', 'done', 'failed', 'stopped', 'skipped'])
const schedule = z.object({
  key: z.string(),
  name: z.string(),
  enabled: z.boolean(),
  own: z.boolean(),
  runnable: z.boolean(),
  next: z.string().nullish(),
  what: extra(z.string()),
  why: extra(z.string().nullish()),
  last: extra(z.object({ state: runState, at: z.string() }).nullish()),
})
const botRun = z.object({
  id: z.string(),
  name: z.string(),
  state: runState,
  word: z.string(),
  reason: z.string(),
  at: z.string(),
  costUsd: extra(z.number()),
  url: extra(z.string()),
  pane: extra(z.string()),
  times: z.number(),
  queued: extra(z.boolean()),
  chosen: extra(z.boolean()),
  job: extra(z.string()),
})
const metrics = z.object({
  days: z.number(),
  runs: z.number(),
  done: z.number(),
  failed: z.number(),
  successPercent: z.number().nullish(),
  quiet: z.number(),
  interventions: z.number(),
  averageCost: z.number().nullish(),
  spent: z.number(),
})
const bot = z.object({
  id: z.string(),
  handle: z.string(),
  kind: z.enum(['workspace', 'independent']),
  workspace: z.string().optional(),
  workspaceId: z.string().optional(),
  state: z.enum(['needsYou', 'working', 'asleep', 'idle']),
  detail: z.string().optional(),
  title: z.string().optional(),
  asleep: z.boolean(),
  nextRun: z.string().optional(),
  nextJob: z.string().optional(),
  schedules: schedule.array(),
  agent: extra(z.string()),
  permission: extra(z.string()),
  wide: extra(z.boolean()),
  muted: extra(z.boolean()),
  spent: extra(z.number()),
  budget: extra(z.number().nullish()),
  runs: extra(botRun.array()),
  metrics: extra(metrics.array()),
})
const report = z.object({
  id: z.string(),
  handle: z.string(),
  pane: z.string(),
  status: z.enum(['ok', 'report', 'needs', 'failed']),
  summary: z.string(),
  at: z.string(),
  job: z.string().optional(),
  reason: z.string().optional(),
  runId: z.string().optional(),
  run: z.object({ id: z.string(), name: z.string(), at: z.string(), state: z.string() }).optional(),
  items: z.array(z.object({ text: z.string(), url: z.string().optional() })),
  costUsd: extra(z.number()),
  seconds: extra(z.number()),
  eventUrl: extra(z.string()),
  read: extra(z.boolean()),
  unread: extra(z.boolean()),
  repeat: extra(z.number()),
})
const approval = z.object({
  id: z.string(),
  handle: z.string(),
  paneId: z.string(),
  rule: z.string(),
  workspace: z.string().optional(),
  type: z.string(),
  subject: z.string(),
  title: z.string().optional(),
  url: z.string().optional(),
  what: z.string(),
  preview: z.string().optional(),
  at: z.string(),
})
const bots = z.object({
  timeZone: z.string(),
  paused: z.boolean(),
  bots: bot.array(),
  reports: report.array(),
  approvals: approval.array(),
})
export const result = z.object({
  ok: z.literal(true),
  outcome: z.enum(['started', 'completed', 'skipped', 'failed']).optional(),
})
export const original = z.object({
  id: z.string(),
  sessionId: z.string(),
  input: z.string(),
  status: z.string(),
  result: z.string().nullish(),
})
export type Bot = z.infer<typeof bot>
export type Bots = z.infer<typeof bots>
export type BotApproval = z.infer<typeof approval>
export type Report = z.infer<typeof report>
export type BotRead = Read<Bots> & { supported: boolean }
/** The bots, read once for the whole frame (`screen.bots`). */
export function useBots(screen: Screen): BotRead {
  const supported = screen.view.info.capabilities.includes('bots')
  const own = useRead(screen, supported && !screen.bots ? '/m1/bots' : undefined, screen.view.data.botsRevision, bots)
  return screen.bots ?? { supported, ...own }
}
