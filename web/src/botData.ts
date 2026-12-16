import { z } from 'zod'
import { useRead, type Screen } from './ui'

const schedule = z.object({
  key: z.string(),
  name: z.string(),
  enabled: z.boolean(),
  own: z.boolean(),
  runnable: z.boolean(),
  next: z.string().nullish(),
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
export function useBots(screen: Screen) {
  const supported = screen.view.info.capabilities.includes('bots')
  return { supported, ...useRead(screen, supported ? '/m1/bots' : undefined, screen.view.data.botsRevision, bots) }
}
