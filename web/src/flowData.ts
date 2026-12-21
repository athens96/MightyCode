import { z } from 'zod'
import type { RunSession } from '../../native/windows/web/src/store/models'
import type { MightyPane } from '../../native/windows/web/src/mighty/types'

// GET /m1/sessions/:id/mighty: the pane's record as the desktop page holds it (its runs) and its Mighty model (the
// diagram's copy). Only the frame is checked here; the desktop components read the inner shapes as the host sends them.
const pane = z
  .object({
    id: z.string(),
    workspaceId: z.string(),
    title: z.string(),
    provider: z.string(),
    status: z.string(),
    graphRuns: z.array(z.looseObject({ id: z.string() })),
  })
  .loose()
const model = z
  .object({
    blocks: z.record(z.string(), z.looseObject({})),
    inputs: z.looseObject({}).nullable().default(null),
    older: z.array(z.looseObject({ id: z.string() })).default([]),
    timeline: z.array(z.looseObject({})).nullable().default(null),
  })
  .loose()
export const flow = z
  .object({
    protocol: z.literal(1),
    revision: z.number(),
    session: pane,
    mighty: model,
    trimmed: z.number().int().nonnegative(),
  })
  .transform((reply) => ({
    revision: reply.revision,
    session: reply.session as unknown as RunSession,
    mighty: reply.mighty as unknown as MightyPane,
    trimmed: reply.trimmed,
  }))
export type Flow = z.output<typeof flow>

// The flow view's words of one language, each a file of its own (flowBuild.mts). Flow.tsx reads them; a conversation that can
// show the flow asks for them early, with the view's own file (Conversation.tsx), so opening it waits for neither (MC-514).
const words: Record<string, () => Promise<{ default: Readonly<Record<string, string>> }>> = {
  en: () => import('virtual:flow-labels/en'),
  ko: () => import('virtual:flow-labels/ko'),
  ja: () => import('virtual:flow-labels/ja'),
  zh: () => import('virtual:flow-labels/zh'),
}
export const flowWords = (language: string) => (words[language] ?? words.en!)()
