import { createHash, timingSafeEqual } from 'node:crypto'
import { z } from 'zod'
import { minute, random, Refusal, type Store } from './store.ts'

/** The web client the operator made in Google Cloud Console (MC-509). */
export type GoogleClient = { id: string; secret: string }
const clientFields = z.object({ client_id: z.string().min(1).max(256), client_secret: z.string().min(1).max(256) })
/** Reads the client JSON Google Cloud Console downloads (`{"web": {...}}`), or its inner object. */
export function readGoogleClient(text: string): GoogleClient {
  const parsed: unknown = JSON.parse(text)
  const inner = z.object({ web: clientFields }).safeParse(parsed)
  const { client_id, client_secret } = inner.success ? inner.data.web : clientFields.parse(parsed)
  return { id: client_id, secret: client_secret }
}

/** Trades the code for tokens at Google. Tests replace it. */
export type Exchange = (form: URLSearchParams) => Promise<unknown>
const tokenEndpoint = 'https://oauth2.googleapis.com/token'
const authEndpoint = 'https://accounts.google.com/o/oauth2/v2/auth'
export const exchangeWithGoogle: Exchange = async (form) => {
  const res = await fetch(tokenEndpoint, {
    method: 'POST',
    headers: { Accept: 'application/json' },
    body: form,
    redirect: 'error',
    signal: AbortSignal.timeout(10_000),
  })
  if (!res.ok) throw new Refusal(502)
  return res.json()
}

const tokens = z.object({ id_token: z.string().max(8192) })
const claims = z.object({
  iss: z.enum(['https://accounts.google.com', 'accounts.google.com']),
  aud: z.string(),
  azp: z.string().optional(),
  sub: z.string().regex(/^[0-9A-Za-z_-]{1,255}$/),
  email: z.email().max(320),
  email_verified: z.literal(true),
  nonce: z.string(),
  exp: z.number(),
  iat: z.number(),
  name: z.string().optional(),
})
export type Identity = { sub: string; email: string; name: string | null; link: string | null }
type Flow = { bind: string; nonce: string; verifier: string; link: string | null; address: string; expires: number }

const flowLife = 10 * minute,
  flowCapacity = 2048,
  flowsPerAddress = 8
const same = (a: string, b: string) => {
  const x = Buffer.from(a),
    y = Buffer.from(b)
  return x.length === y.length && timingSafeEqual(x, y)
}
// Display names are only shown back in the admin list: no control or format characters, at most 64 characters.
const displayName = (name: string | undefined) => {
  const text = name?.replace(/[\p{Cc}\p{Cf}]/gu, '').trim().slice(0, 64)
  return text ? text : null
}

/**
 * Google sign-in with OpenID Connect: authorization code with PKCE, `state` and `nonce`. The code is traded on the
 * server with the client secret, so the ID token comes straight from Google over TLS and its claims are checked
 * without fetching Google's keys (OpenID Connect Core 3.1.3.7). Only a verified email is accepted.
 */
export class Google {
  readonly store: Store
  readonly client: GoogleClient
  readonly redirect: string
  private exchange: Exchange
  private flows = new Map<string, Flow>()
  constructor(store: Store, origin: string, client: GoogleClient, exchange: Exchange = exchangeWithGoogle) {
    this.store = store
    this.client = client
    this.redirect = origin + '/api/google/callback'
    this.exchange = exchange
  }
  /** `bind` goes in the browser's cookie: only the browser that began a flow can finish it (no login CSRF). */
  begin(address: string, link: string | null) {
    const now = this.store.now()
    const own: string[] = []
    for (const [key, flow] of this.flows) {
      if (flow.expires <= now) this.flows.delete(key)
      else if (flow.address === address) own.push(key)
    }
    for (const key of own.slice(0, Math.max(0, own.length - flowsPerAddress + 1))) this.flows.delete(key)
    // A full table refuses new flows rather than dropping other browsers' sign-ins in progress.
    if (this.flows.size >= flowCapacity) throw new Refusal(429)
    const state = random(),
      bind = random(),
      nonce = random(),
      verifier = random(48)
    this.flows.set(state, { bind, nonce, verifier, link, address, expires: now + flowLife })
    const url = new URL(authEndpoint)
    url.search = new URLSearchParams({
      client_id: this.client.id,
      redirect_uri: this.redirect,
      response_type: 'code',
      scope: 'openid email profile',
      state,
      nonce,
      code_challenge: createHash('sha256').update(verifier).digest('base64url'),
      code_challenge_method: 'S256',
      prompt: 'select_account',
    }).toString()
    return { url: url.toString(), bind }
  }
  async finish(state: string, code: string, bind: string): Promise<Identity> {
    const flow = this.flows.get(state)
    if (flow && flow.expires <= this.store.now()) this.flows.delete(state)
    // Another browser holding the state cannot end this browser's flow; the right browser uses it up.
    if (!flow || flow.expires <= this.store.now() || !bind || !same(flow.bind, bind)) throw new Refusal()
    this.flows.delete(state)
    if (!/^[\x21-\x7e]{1,2048}$/.test(code)) throw new Refusal(400)
    const answer = tokens.safeParse(
      await this.exchange(
        new URLSearchParams({
          code,
          client_id: this.client.id,
          client_secret: this.client.secret,
          redirect_uri: this.redirect,
          grant_type: 'authorization_code',
          code_verifier: flow.verifier,
        }),
      ),
    )
    if (!answer.success) throw new Refusal(502)
    const [, payload = ''] = answer.data.id_token.split('.')
    let token: z.infer<typeof claims>
    try {
      token = claims.parse(JSON.parse(Buffer.from(payload, 'base64url').toString('utf8')))
    } catch {
      throw new Refusal()
    }
    const now = this.store.now()
    if (token.aud !== this.client.id || (token.azp !== undefined && token.azp !== this.client.id)) throw new Refusal()
    if (token.exp <= now || token.iat > now + 5 * minute || !same(token.nonce, flow.nonce)) throw new Refusal()
    return { sub: token.sub, email: token.email.toLowerCase(), name: displayName(token.name), link: flow.link }
  }
}
