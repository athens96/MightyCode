import { z } from 'zod'
import { Failure, type Computer, type Pipe } from './protocol'

export const receipt = z.object({
  state: z.enum(['accepted', 'rejected', 'pending', 'unknown']),
  status: z.number().int().optional(),
  sessionId: z.string().optional(),
  runId: z.string().optional(),
  entryId: z.string().optional(),
  id: z.string().optional(),
})
export type Result = z.infer<typeof receipt> & { actionId: string }
type Record = { actionId: string; at: number }
const saved = z.array(z.object({ actionId: z.uuidv4(), at: z.number().int() })).max(64)

// A lookup key survives a reload in this tab. Never store an instruction or a credential.
const prefix = 'mighty-web-request-'
export class Receipts {
  private open = new Map<string, Record[]>()
  key(host: Computer, pipe: Pipe) {
    return prefix + host.serverId + '-' + (pipe.device ?? 'temporary')
  }
  // Sign-out: this tab keeps no computer, browser or action ID of the account (docs/web-client.md).
  clear() {
    this.open.clear()
    try {
      const keys = Array.from({ length: sessionStorage.length }, (_, i) => sessionStorage.key(i))
      for (const key of keys) if (key?.startsWith(prefix)) sessionStorage.removeItem(key)
    } catch {
      /* Nothing was kept where storage is closed. */
    }
  }
  entries(key: string) {
    const memory = this.open.get(key)
    if (memory) return memory
    let entries: Record[] = []
    try {
      entries = saved
        .parse(JSON.parse(sessionStorage.getItem(key) ?? '[]'))
        .filter((row) => row.at > Date.now() - 30 * 86400_000)
    } catch {
      /* Private browsing may only allow in-memory lookups. */
    }
    this.open.set(key, entries)
    return entries
  }
  private save(key: string, rows: Record[]) {
    this.open.set(key, rows)
    try {
      if (!rows.length) sessionStorage.removeItem(key)
      else sessionStorage.setItem(key, JSON.stringify(rows))
    } catch {
      /* Memory is still authoritative for this tab. */
    }
  }
  start(key: string) {
    const rows = this.entries(key)
    if (rows.length >= 64) throw new Failure('busy')
    const actionId = crypto.randomUUID()
    this.save(key, [...rows, { actionId, at: Date.now() }])
    return actionId
  }
  forget(key: string, id: string) {
    this.save(
      key,
      this.entries(key).filter((row) => row.actionId !== id),
    )
  }
}
