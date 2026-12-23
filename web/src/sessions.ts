import { z } from 'zod'
import type { MobilePermission, MobileSessionDetail } from '../../mobile/src/api/types'
import { session } from './protocol'
// MC-523: a request's source; a shape this page does not know is left out, never an error.
const source = z.object({ kind: z.string(), name: z.string().optional() }).optional().catch(undefined)
const entry = z.object({ id: z.string(), kind: z.string(), text: z.string(), timestamp: z.string(), source })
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
const option = z.object({ id: z.string(), label: z.string() })
// MC-506: what the pane runs with, for a browser the computer lets change it (full access is never offered).
export const paneSettings = z.object({
  editable: z.boolean(),
  model: z.string(),
  permissionMode: z.string(),
  options: z.object({ models: option.array(), permissionModes: option.array() }),
})
export type PaneSettings = z.infer<typeof paneSettings>
// MC-524: the values the app's own composer shows for the pane, sent by a newer app only. Seeing them grants no change.
const pills = z.object({
  model: z.string(),
  permission: z.string(),
  unlocked: z.boolean(),
  showsEffort: z.boolean(),
  effort: z.string(),
  showsFast: z.boolean(),
  fast: z.boolean(),
  contextPercent: z.number().optional(),
})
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
  settings: paneSettings.optional(),
  composer: pills.optional().catch(undefined),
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
