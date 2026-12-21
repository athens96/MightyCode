import {
  generateRegistrationOptions,
  generateAuthenticationOptions,
  verifyRegistrationResponse,
  verifyAuthenticationResponse,
} from '@simplewebauthn/server'
import { z } from 'zod'
import { digest, id, minute, random, Refusal, Store } from './store.ts'

const bytes = z.string().regex(/^[A-Za-z0-9_-]+$/)
const credential = z.strictObject({
  id: bytes,
  rawId: bytes,
  type: z.literal('public-key'),
  authenticatorAttachment: z.enum(['platform', 'cross-platform']).optional(),
  clientExtensionResults: z.object({}),
})
const registration = credential.extend({
  response: z.strictObject({
    clientDataJSON: bytes,
    attestationObject: bytes,
    authenticatorData: bytes.optional(),
    publicKey: bytes.optional(),
    publicKeyAlgorithm: z.number().optional(),
    transports: z.array(z.string()).optional(),
  }),
})
const assertion = credential.extend({
  response: z.strictObject({
    clientDataJSON: bytes,
    authenticatorData: bytes,
    signature: bytes,
    userHandle: bytes.optional(),
  }),
})
type Flow = { challenge: string; expires: number; address: string } & (
  { kind: 'register'; account: string; recovery?: string } | { kind: 'login' }
)

const flowCapacity = 2048,
  flowsPerAddress = 8

export class Passkeys {
  readonly store: Store
  readonly origin: string
  readonly rpID: string
  private flows = new Map<string, Flow>()
  constructor(store: Store, origin: string) {
    this.store = store
    this.origin = origin
    this.rpID = new URL(origin).hostname
  }
  // A full table drops the oldest flow instead of refusing everyone, and one address keeps only its newest few,
  // so a handful of addresses cannot lock out every login and registration (MC-500).
  private issue(flow: Flow) {
    const now = this.store.now()
    const own: string[] = []
    for (const [key, pending] of this.flows) {
      if (pending.expires <= now) this.flows.delete(key)
      else if (pending.address === flow.address) own.push(key)
    }
    for (const key of own.slice(0, Math.max(0, own.length - flowsPerAddress + 1))) this.flows.delete(key)
    for (const key of this.flows.keys()) {
      if (this.flows.size < flowCapacity) break
      this.flows.delete(key)
    }
    const ticket = random()
    this.flows.set(ticket, flow)
    return ticket
  }
  private take(ticket: string) {
    const flow = this.flows.get(ticket)
    this.flows.delete(ticket)
    if (!flow || flow.expires <= this.store.now()) throw new Refusal()
    return flow
  }
  async beginRegistration(code: string | undefined, address: string) {
    const recovery = code ? digest(code) : undefined
    const row = recovery ? this.store.one('SELECT id FROM accounts WHERE recovery=?', recovery) : undefined
    if (recovery && !row) throw new Refusal()
    const account = row ? id.parse(row.id) : random()
    const options = await generateRegistrationOptions({
      rpID: this.rpID,
      rpName: 'Mighty Code',
      userID: new Uint8Array(Buffer.from(account, 'base64url')),
      userName: 'Mighty Code ' + account.slice(0, 8),
      attestationType: 'none',
      authenticatorSelection: { residentKey: 'required', userVerification: 'required' },
    })
    return {
      options,
      ticket: this.issue({
        kind: 'register',
        account,
        address,
        recovery,
        challenge: options.challenge,
        expires: this.store.now() + 5 * minute,
      }),
    }
  }
  async register(ticket: string, body: unknown) {
    const flow = this.take(ticket)
    if (flow.kind !== 'register') throw new Refusal()
    const response = registration.parse(body)
    const result = await verifyRegistrationResponse({
      response,
      expectedChallenge: flow.challenge,
      expectedOrigin: this.origin,
      expectedRPID: this.rpID,
      requireUserVerification: true,
    }).catch(() => {
      throw new Refusal()
    })
    if (!result.verified) throw new Refusal()
    const { credential } = result.registrationInfo
    const recovery = random(24)
    const db = this.store
    const tokens = db.transaction(() => {
      const key = Buffer.from(credential.publicKey).toString('base64url')
      if (db.one('SELECT 1 FROM accounts WHERE passkey=?', credential.id)) throw new Refusal(409)
      if (flow.recovery) {
        if (
          !db.run(
            'UPDATE accounts SET recovery=?,passkey=?,publicKey=?,counter=? WHERE id=? AND recovery=?',
            digest(recovery),
            credential.id,
            key,
            credential.counter,
            flow.account,
            flow.recovery,
          )
        )
          throw new Refusal()
        for (const table of ['devices', 'sessions'])
          db.run(`UPDATE ${table} SET revoked=? WHERE account=? AND revoked IS NULL`, db.now(), flow.account)
        // A confirmation made with the old credentials must not finish after recovery.
        db.run('DELETE FROM linking WHERE account=?', flow.account)
        db.log(flow.account, 'recover')
      } else {
        db.run(
          'INSERT INTO accounts VALUES(?,?,?,?,?)',
          flow.account,
          digest(recovery),
          credential.id,
          key,
          credential.counter,
        )
        db.log(flow.account, 'register')
      }
      return db.start(flow.account)
    })
    return { tokens, recovery }
  }
  async beginLogin(address: string) {
    const options = await generateAuthenticationOptions({ rpID: this.rpID, userVerification: 'required' })
    return {
      options,
      ticket: this.issue({
        kind: 'login',
        address,
        challenge: options.challenge,
        expires: this.store.now() + 5 * minute,
      }),
    }
  }
  async login(ticket: string, body: unknown) {
    const flow = this.take(ticket)
    if (flow.kind !== 'login') throw new Refusal()
    const response = assertion.parse(body)
    const row = this.store.one('SELECT id,publicKey,counter FROM accounts WHERE passkey=?', response.id)
    if (!row) throw new Refusal()
    const account = id.parse(row.id)
    if (response.response.userHandle !== account) throw new Refusal()
    // An account with a Google account signs in with Google only (MC-509).
    if (this.store.one('SELECT 1 FROM members WHERE account=? AND sub IS NOT NULL', account)) throw new Refusal(403)
    const counter = z.number().int().parse(row.counter)
    const result = await verifyAuthenticationResponse({
      response,
      expectedChallenge: flow.challenge,
      expectedOrigin: this.origin,
      expectedRPID: this.rpID,
      requireUserVerification: true,
      credential: {
        id: response.id,
        publicKey: new Uint8Array(Buffer.from(bytes.parse(row.publicKey), 'base64url')),
        counter,
      },
    }).catch(() => {
      throw new Refusal()
    })
    if (!result.verified) throw new Refusal()
    return this.store.transaction(() => {
      if (
        !this.store.run(
          'UPDATE accounts SET counter=? WHERE id=? AND passkey=? AND counter=?',
          result.authenticationInfo.newCounter,
          account,
          response.id,
          counter,
        )
      )
        throw new Refusal()
      return this.store.start(account)
    })
  }
}
