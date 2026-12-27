import { z } from 'zod'
import type { MobileWorkspace, MobileSessionSummary } from '../../mobile/src/api/types'

// The site's CSP allows no eval: zod's probe for compiled parsers (new Function) would only report a violation each load.
z.config({ jitless: true })

// The default relay. A build may name another one in VITE_MIGHTY_RELAY (a wss:// origin, checked in
// vite.config.mts). The site's CSP connect-src and the hosts' invitations must name the same address.
export const relay: string = import.meta.env.VITE_MIGHTY_RELAY || 'wss://mighty-relay.athens96.workers.dev'
export const serverId = z
  .string()
  .regex(/^[a-f0-9]{64}$/)
  .brand<'ServerId'>()
export const publicKey = z.string().regex(/^[a-zA-Z0-9+/]{43}=$/)
export const computer = z.object({
  serverId,
  name: z
    .string()
    .trim()
    .min(1)
    .max(128)
    .regex(/^[^\p{Cc}\u202a-\u202e\u2066-\u2069]+$/u),
  platform: z.enum(['darwin', 'win32']),
  publicKey,
  lastSeen: z.number().int().nonnegative(),
})
export type Computer = z.infer<typeof computer>
export function label(host: Computer) {
  return `${host.name} · ${host.platform === 'darwin' ? 'Mac' : 'Windows'} · ${host.serverId.slice(0, 6)}`
}

export const info = z.object({
  protocol: z.literal(1),
  web: z.literal(1),
  capabilities: z.array(z.string()),
  agents: z.array(z.string()),
  appVersion: z.string().optional(),
  // MC-506: `settings` is sent only by a computer that lets this browser change a pane's model and permission mode.
  access: z.object({
    read: z.literal(true),
    execute: z.boolean(),
    respond: z.boolean(),
    settings: z.boolean().default(false),
  }),
})
export type Info = z.infer<typeof info>
const workspace = z.object({ id: z.string(), name: z.string() }) satisfies z.ZodType<
  Pick<MobileWorkspace, 'id' | 'name'>
>
const tone = z.enum(['run', 'wait', 'done', 'err', 'stop', 'idle'])
// MC-524: what the app's own sidebar row says of the pane, sent by a newer app only. A parent or a fork's source is named only when
// this browser sees it. One this page cannot read counts as not sent.
const row = z.object({
  tone,
  settled: z.boolean(),
  beta: z.boolean(),
  meta: z.string(),
  agent: z.string().optional(),
  agentLabel: z.string().optional(),
  wait: z.string().optional(),
  worktree: z.string().optional(),
  bot: z.string().optional(),
  forkedFrom: z.string().optional(),
  child: z.object({ parent: z.string(), word: z.string(), tone }).optional(),
})
export const session = z.object({
  id: z.string(),
  workspaceId: z.string(),
  title: z.string(),
  provider: z.string(),
  status: z.enum(['idle', 'running', 'completed', 'error', 'stopped']),
  revision: z.number(),
  pendingPermissions: z.number(),
  // Of the permissions above, the ones this browser cannot answer even with respond.
  computerPermissions: z.number().int().nonnegative().optional(),
  pendingQuestions: z.number(),
  queued: z.number(),
  updatedAt: z.string(),
  hostOnly: z.boolean().optional(),
  waiting: z.object({ total: z.number() }).optional(),
  preview: z.object({ kind: z.string(), text: z.string() }).optional(),
  row: row.optional().catch(undefined),
}) satisfies z.ZodType<Pick<MobileSessionSummary, 'id' | 'workspaceId' | 'status' | 'title' | 'revision'>>
export type Session = z.infer<typeof session>
export const state = z.object({
  protocol: z.literal(1),
  revision: z.number(),
  botsRevision: z.number().optional(),
  loopsRevision: z.number().optional(),
  workspaces: z.array(workspace),
  sessions: z.array(session),
})
export type State = z.infer<typeof state>
export type Problem =
  | 'invalid'
  | 'unsupported'
  | 'timeout'
  | 'slow'
  | 'keyChanged'
  | 'offline'
  | 'revoked'
  | 'denied'
  | 'busy'
  | 'protocol'
  | 'failed'
  | 'gone'
  | 'unknown'
  | 'large'
  | 'disabled'
  | 'storage'
  | 'authOffline'
  | 'signInAgain'
  | 'passkeyError'
  | 'googleOff'
  | 'protectedAccount'
  | 'badRequest'
  | 'linkExpired'
  | 'linkConflict'
export class Failure extends Error {
  constructor(
    readonly reason: Problem,
    readonly status?: number,
    // Set when a command's reply is lost: the receipt to look up before anything is sent again.
    readonly actionId?: string,
  ) {
    super(reason)
  }
}
export function reason(error: unknown): Problem {
  return error instanceof Failure ? error.reason : 'failed'
}
export type Notice = { scope: string; revision: number }
export interface Pipe {
  readonly device?: string
  request(method: 'GET' | 'POST', path: string, body?: unknown): Promise<unknown>
  close(): void
  // MC-514: tells the computer the tab was hidden or shown, so it looks for changes less often meanwhile.
  hidden?(hidden: boolean): void
}
export type Stage = 'account' | 'relay' | 'handshake' | 'approval' | 'capabilities' | 'state' | 'session'
export interface ConnectionEvents {
  stage?(step: Stage): void
  /** `phone`: a phone paired with the computer can allow this browser too (MC-393); an older app never says so. */
  pending(phone?: boolean): void
  notify(event: Notice): void
  closed(error: Failure): void
}
export type Connect = (host: Computer, events: ConnectionEvents, signal: AbortSignal) => Promise<Pipe>
export const pathId = (id: string) => encodeURIComponent(id)
