import { z } from 'zod'
import type { MobilePermission, MobileSessionDetail } from '../../mobile/src/api/types'
import { session } from './protocol'
const entry = z.object({ id: z.string(), kind: z.string(), text: z.string(), timestamp: z.string() })
const question = z.object({
  header: z.string(),
  question: z.string(),
  multiSelect: z.boolean(),
  options: z.array(z.object({ label: z.string(), description: z.string() })),
})
export const permission = z.object({
  id: z.string(),
  runId: z.string(),
  toolName: z.string(),
  title: z.string(),
  headline: z.string().optional(),
  summary: z.string(),
  fields: z.array(z.object({ label: z.string(), value: z.string() })),
  canAllow: z.boolean(),
  questionnaire: z.object({ allowPartial: z.boolean().optional(), questions: question.array() }).optional(),
  plan: z.string().optional(),
  receivedAt: z.string().optional(),
  antigravity: z
    .object({ actions: z.array(z.object({ displayName: z.string(), target: z.string().optional() })) })
    .optional(),
}) satisfies z.ZodType<Pick<MobilePermission, 'id' | 'runId' | 'canAllow' | 'summary'>>
export type Permission = z.infer<typeof permission>
export const detail = z.object({
  protocol: z.literal(1),
  revision: z.number(),
  session,
  entries: entry.array(),
  hasOlder: z.boolean().default(false),
  permissions: permission.array(),
  queued: z.array(z.object({ id: z.string(), text: z.string() })),
  hostOnly: z.boolean().default(false),
  changes: z.string().array().default([]),
}) satisfies z.ZodType<Pick<MobileSessionDetail, 'revision' | 'queued'>>
export const page = z.object({ entries: entry.array(), hasMore: z.boolean() })
export type Detail = z.infer<typeof detail>
export type Page = z.infer<typeof page>
export const created = z.object({ sessionId: z.string().min(1) })
export const submitted = z.object({
  accepted: z.enum(['started', 'steered', 'queued']),
  entryId: z.string().optional(),
  runId: z.string().optional(),
})
export const stopped = z.object({ stopped: z.boolean() })
