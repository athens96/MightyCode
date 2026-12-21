import { createCipheriv, createDecipheriv, createHash, randomBytes, timingSafeEqual } from 'node:crypto'
import { z } from 'zod'
import { id, minute, random, Refusal, type Store } from './store.ts'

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
/** `link`: the passkey account this Google account joins. `family`: the session this sign-in replaces. */
export type Identity = { sub: string; email: string; name: string | null; link: string | null; family: string | null }
// The whole flow travels sealed in the browser's Lax cookie (MC-512): the server keeps no table of pending flows
// that many addresses could fill to refuse everyone else.
const flow = z.strictObject({
  state: id,
  nonce: id,
  verifier: z.string().regex(/^[A-Za-z0-9_-]{64}$/),
  link: id.nullable(),
  family: id.nullable(),
  expires: z.number(),
})
type Flow = z.infer<typeof flow>

export const flowLife = 10 * minute
// Used states are kept until their flow would expire anyway. The cap only drops the oldest: it never refuses.
const usedCapacity = 65536
const sealing = 'aes-256-gcm',
  label = Buffer.from('mighty-code google flow v1')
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
  // Made at each start, so a restart only ends the sign-ins in progress.
  private key = randomBytes(32)
  private used = new Map<string, number>()
  constructor(store: Store, origin: string, client: GoogleClient, exchange: Exchange = exchangeWithGoogle) {
    this.store = store
    this.client = client
    this.redirect = origin + '/api/google/callback'
    this.exchange = exchange
  }
  private seal(value: Flow) {
    const iv = randomBytes(12)
    const cipher = createCipheriv(sealing, this.key, iv)
    cipher.setAAD(label)
    const body = Buffer.concat([cipher.update(JSON.stringify(value), 'utf8'), cipher.final()])
    return Buffer.concat([iv, body, cipher.getAuthTag()]).toString('base64url')
  }
  private open(sealed: string): Flow | undefined {
    if (!/^[A-Za-z0-9_-]{40,1024}$/.test(sealed)) return
    const bytes = Buffer.from(sealed, 'base64url')
    try {
      const decipher = createDecipheriv(sealing, this.key, bytes.subarray(0, 12))
      decipher.setAAD(label)
      decipher.setAuthTag(bytes.subarray(bytes.length - 16))
      const text = Buffer.concat([decipher.update(bytes.subarray(12, bytes.length - 16)), decipher.final()])
      return flow.parse(JSON.parse(text.toString('utf8')))
    } catch {
      return
    }
  }
  /**
   * The returned `cookie` is the sealed flow for the browser's cookie: only the browser that began a flow can finish
   * it (no login CSRF), and nothing about it is kept here until it finishes.
   */
  begin(link: string | null, family: string | null) {
    const state = random(),
      nonce = random(),
      verifier = random(48)
    const cookie = this.seal({ state, nonce, verifier, link, family, expires: this.store.now() + flowLife })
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
    return { url: url.toString(), cookie }
  }
  /** Each state finishes once. Another browser holding the state, without this browser's cookie, cannot end it. */
  private use(state: string, expires: number) {
    const now = this.store.now()
    for (const [key, end] of this.used) {
      if (end > now && this.used.size < usedCapacity) break
      this.used.delete(key)
    }
    if (this.used.has(state)) return false
    this.used.set(state, expires)
    return true
  }
  async finish(state: string, code: string, sealed: string): Promise<Identity> {
    const begun = this.open(sealed)
    if (!begun || begun.expires <= this.store.now() || !same(begun.state, state)) throw new Refusal()
    if (!this.use(begun.state, begun.expires)) throw new Refusal()
    if (!/^[\x21-\x7e]{1,2048}$/.test(code)) throw new Refusal(400)
    const answer = tokens.safeParse(
      await this.exchange(
        new URLSearchParams({
          code,
          client_id: this.client.id,
          client_secret: this.client.secret,
          redirect_uri: this.redirect,
          grant_type: 'authorization_code',
          code_verifier: begun.verifier,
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
    if (token.exp <= now || token.iat > now + 5 * minute || !same(token.nonce, begun.nonce)) throw new Refusal()
    return {
      sub: token.sub,
      email: token.email.toLowerCase(),
      name: displayName(token.name),
      link: begun.link,
      family: begun.family,
    }
  }
}
